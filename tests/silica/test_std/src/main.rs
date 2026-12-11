use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TLS_DROPS: AtomicUsize = AtomicUsize::new(0);

struct DropCounter(usize);

impl Drop for DropCounter {
    fn drop(&mut self) {
        TLS_DROPS.fetch_add(self.0, Ordering::SeqCst);
    }
}

thread_local! {
    static WORKER_TLS: DropCounter = const { DropCounter(1) };
}

fn check(cond: bool, msg: &str) {
    if !cond {
        eprintln!("SILICA-RUST-STD: FAIL: {msg}");
        std::process::exit(1);
    }
}

fn test_args_and_env() {
    let args: Vec<_> = env::args().collect();
    check(!args.is_empty(), "env::args() must include argv[0]");

    unsafe {
        env::set_var("SILICA_STD_KEY", "capability_native");
    }
    check(
        env::var("SILICA_STD_KEY").as_deref() == Ok("capability_native"),
        "env::var roundtrip",
    );
    let found = env::vars().any(|(k, v)| k == "SILICA_STD_KEY" && v == "capability_native");
    check(found, "env::vars() must include newly set var");

    unsafe {
        env::remove_var("SILICA_STD_KEY");
    }
    check(env::var("SILICA_STD_KEY").is_err(), "env::remove_var clears key");

    println!("[std] args+env: ok (argc={})", args.len());
}

fn test_random_and_hashmap() {
    let mut map = HashMap::new();
    for i in 0..64u32 {
        map.insert(format!("key-{i}"), i * i);
    }
    check(map.len() == 64 && map.get("key-7") == Some(&49), "HashMap insert/lookup");

    // Verify RandomState draws distinct entropy from Silica CSPRNG.
    let mut hashes = Vec::new();
    for _ in 0..4 {
        let mut h = RandomState::new().build_hasher();
        h.write(b"silica-entropy-probe");
        hashes.push(h.finish());
    }
    let all_equal = hashes.windows(2).all(|w| w[0] == w[1]);
    check(!all_equal, "RandomState must draw non-constant entropy from getentropy");

    println!("[std] random+hashmap: ok");
}

fn test_time_and_sleep() {
    let t0 = Instant::now();
    thread::sleep(Duration::from_millis(25));
    let dt = t0.elapsed();
    check(dt >= Duration::from_millis(15), "Instant::elapsed after 25ms sleep");

    let wall = SystemTime::now();
    check(wall.duration_since(UNIX_EPOCH).is_ok(), "SystemTime::now >= UNIX_EPOCH");

    println!("[std] time+sleep: ok ({:?})", dt);
}

fn test_concurrency() {
    let par = thread::available_parallelism().expect("available_parallelism");
    check(par.get() >= 1, "available_parallelism >= 1");

    // Mutex + Condvar + RwLock + OnceLock + mpsc + TLS destructors
    static INIT: OnceLock<u64> = OnceLock::new();
    let shared = Arc::new((Mutex::new(0usize), Condvar::new()));
    let rw = Arc::new(RwLock::new(Vec::<usize>::new()));
    let (tx, rx) = mpsc::channel::<usize>();

    let mut handles = Vec::new();
    for id in 0..4usize {
        let shared = Arc::clone(&shared);
        let rw = Arc::clone(&rw);
        let tx = tx.clone();
        let h = thread::Builder::new()
            .name(format!("worker-{id}"))
            .spawn(move || {
                WORKER_TLS.with(|c| check(c.0 == 1, "thread_local init"));
                let _ = INIT.get_or_init(|| 0x5111_CA00);
                thread::yield_now();

                {
                    let mut w = rw.write().unwrap();
                    w.push(id);
                }
                {
                    let r = rw.read().unwrap();
                    check(!r.is_empty(), "RwLock read sees written value");
                }

                tx.send(id + 10).unwrap();

                let (lock, cv) = &*shared;
                let mut g = lock.lock().unwrap();
                *g += 1;
                if *g == 4 {
                    cv.notify_all();
                } else {
                    while *g < 4 {
                        g = cv.wait(g).unwrap();
                    }
                }
                id * 3
            })
            .expect("thread::spawn");
        handles.push(h);
    }
    drop(tx);

    let mut sum = 0usize;
    for (i, h) in handles.into_iter().enumerate() {
        let ret = h.join().expect("thread join");
        check(ret == i * 3, "thread return value");
        sum += ret;
    }
    check(sum == 18, "thread return sum");
    check(INIT.get() == Some(&0x5111_CA00), "OnceLock initialized");

    let mut received: Vec<usize> = rx.iter().collect();
    received.sort_unstable();
    check(received == vec![10, 11, 12, 13], "mpsc channel received all items");
    check(TLS_DROPS.load(Ordering::SeqCst) == 4, "all 4 thread_local destructors ran");

    // thread::park / unpark
    let main_thread = thread::current();
    let unparker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        main_thread.unpark();
    });
    thread::park();
    unparker.join().unwrap();

    println!("[std] concurrency+tls-dtor: ok (cpus={}, tls_drops={})", par, TLS_DROPS.load(Ordering::SeqCst));
}

fn test_pipe() {
    let (mut reader, mut writer) = io::pipe().expect("io::pipe");
    let t = thread::spawn(move || {
        writer.write_all(b"silica-pipe-payload-12345").unwrap();
    });
    let mut out = String::new();
    reader.read_to_string(&mut out).expect("pipe read_to_string");
    t.join().unwrap();
    check(out == "silica-pipe-payload-12345", "pipe roundtrip");
    println!("[std] pipe: ok");
}

fn test_fs_and_confinement() {
    let cwd = env::current_dir().expect("current_dir");
    check(!cwd.as_os_str().is_empty(), "current_dir non-empty");

    // Work inside granted `/work` capability directory.
    env::set_current_dir("/work").expect("set_current_dir(/work)");
    check(env::current_dir().unwrap() == Path::new("/work"), "current_dir == /work");

    // Basic create / write / seek / read / truncate / metadata
    let p = Path::new("/work/std_basic.txt");
    {
        let mut f = File::create(p).expect("File::create");
        f.write_all(b"hello silica std!").expect("write_all");
        f.sync_all().expect("sync_all");
    }
    {
        let mut f = OpenOptions::new().read(true).write(true).open(p).expect("OpenOptions rw");
        let meta = f.metadata().expect("metadata");
        check(meta.is_file() && meta.len() == 17, "metadata size == 17");
        f.seek(SeekFrom::Start(6)).expect("seek");
        let mut tail = String::new();
        f.read_to_string(&mut tail).expect("read_to_string");
        check(tail == "silica std!", "seek+read content");
        f.set_len(5).expect("truncate");
    }
    check(fs::read_to_string(p).unwrap() == "hello", "post-truncate content");

    // Bulk 80 KiB file (> 64 KiB lent-frame chunk boundary)
    let bulk_path = Path::new("/work/std_bulk.bin");
    let expected: Vec<u8> = (0..81920u32).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
    fs::write(bulk_path, &expected).expect("80KiB fs::write");
    let got = fs::read(bulk_path).expect("80KiB fs::read");
    check(got == expected, "80KiB bulk read/write byte-exact");

    // Copy + rename + subdir + read_dir + canonicalize + remove_dir_all
    let copy_path = Path::new("/work/std_copy.txt");
    fs::copy(p, copy_path).expect("fs::copy");
    check(fs::read_to_string(copy_path).unwrap() == "hello", "fs::copy content");

    let sub = Path::new("/work/std_sub");
    fs::create_dir(sub).expect("create_dir");
    let moved = Path::new("/work/std_sub/moved.txt");
    fs::rename(copy_path, moved).expect("fs::rename");
    check(fs::canonicalize("std_sub/./moved.txt").unwrap() == moved, "canonicalize");

    let mut names: Vec<String> = fs::read_dir(sub)
        .expect("read_dir")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    check(names == vec!["moved.txt"], "read_dir entries");

    fs::remove_dir_all(sub).expect("remove_dir_all");
    fs::remove_file(p).expect("remove_file basic");
    fs::remove_file(bulk_path).expect("remove_file bulk");

    // Trust-boundary attack tests: zero ambient authority, fail-closed confinement.
    let esc = File::open("/work/../ro");
    check(
        matches!(esc.as_ref().err().map(|e| e.kind()), Some(ErrorKind::PermissionDenied)),
        "path traversal /work/../ro must fail with PermissionDenied",
    );
    let esc_create = File::create("/work/../../escape.txt");
    check(
        matches!(esc_create.as_ref().err().map(|e| e.kind()), Some(ErrorKind::PermissionDenied)),
        "path traversal create must fail with PermissionDenied",
    );
    let ro_write = File::create("/ro/should_fail.txt");
    check(
        matches!(ro_write.as_ref().err().map(|e| e.kind()), Some(ErrorKind::PermissionDenied)),
        "write to read-only grant /ro must fail with PermissionDenied",
    );
    let ungranted = File::open("/etc/passwd");
    check(ungranted.is_err(), "ungranted /etc/passwd must fail");

    println!("[std] fs+confinement: ok");
}

fn test_deleted_posix_legacy() {
    let err = Command::new("/bin/sh").spawn().expect_err("Command::spawn must be Unsupported");
    check(err.kind() == ErrorKind::Unsupported, "Command::spawn returns ErrorKind::Unsupported");
    println!("[std] deleted-posix-legacy: ok");
}

fn test_net() {
    // Localhost & numeric ToSocketAddrs
    let addrs: Vec<_> = "localhost:8080".to_socket_addrs().expect("localhost lookup").collect();
    check(!addrs.is_empty() && addrs[0].ip().is_loopback() && addrs[0].port() == 8080, "localhost:8080");

    // Trust-boundary attack tests: hostedcheck grants `silica.net.Tcp:listen=7` only.
    let ungranted_bind = TcpListener::bind("0.0.0.0:18181");
    check(
        matches!(ungranted_bind.as_ref().err().map(|e| e.kind()), Some(ErrorKind::PermissionDenied)),
        "binding ungranted port 18181 must fail with PermissionDenied",
    );
    let ungranted_connect = TcpStream::connect("10.0.2.2:19876");
    check(
        matches!(ungranted_connect.as_ref().err().map(|e| e.kind()), Some(ErrorKind::PermissionDenied)),
        "outbound connect without connect capability must fail with PermissionDenied",
    );

    // Granted capability: binding port 0 takes the granted port 7, nonblocking accept -> WouldBlock.
    let listener = TcpListener::bind("0.0.0.0:0").expect("TcpListener::bind(0.0.0.0:0)");
    let port = listener.local_addr().expect("local_addr").port();
    check(port == 7, "binding port 0 takes granted port 7");
    listener.set_nonblocking(true).expect("set_nonblocking(true)");
    match listener.accept() {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        other => check(false, &format!("expected WouldBlock on idle accept, got {other:?}")),
    }

    // Serve one real TCP connection from the host over QEMU user-net port forwarding.
    listener.set_nonblocking(false).expect("set_nonblocking(false)");
    println!("SILICA-RUST-STD: LISTENING ON PORT {port}");
    let (mut stream, peer) = listener.accept().expect("TcpListener::accept");
    stream.set_nodelay(true).expect("set_nodelay");
    stream.set_read_timeout(Some(Duration::from_secs(5))).expect("set_read_timeout");
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while line.len() < 128 {
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                line.push(byte[0]);
                if byte[0] == b'\n' {
                    break;
                }
            }
            Err(e) => check(false, &format!("tcp read failed: {e}")),
        }
    }
    let reply: Vec<u8> = line.iter().map(|b| b.to_ascii_uppercase()).collect();
    stream.write_all(&reply).expect("tcp write_all");
    let _ = stream.shutdown(Shutdown::Both);
    println!("[std] net (confinement + live TCP echo from {peer}): ok");
}

fn main() {
    println!("SILICA-RUST-STD: START");
    test_args_and_env();
    test_random_and_hashmap();
    test_time_and_sleep();
    test_concurrency();
    test_pipe();
    test_fs_and_confinement();
    test_deleted_posix_legacy();
    test_net();
    println!("SILICA-RUST-STD: PASS");
}
