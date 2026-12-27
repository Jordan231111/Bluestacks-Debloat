//! Stand-in for the two executables in a disposable CLI fixture. The sockets
//! are only for local ownership checks. No network data is sent or accepted.
use std::{env, fs, net::TcpListener, thread, time::Duration};

fn listen(port: u16) {
    let _socket = TcpListener::bind(("127.0.0.1", port)).unwrap();
    // Tests own their player and private server. Bound the lifetime even if
    // the test runner itself exits unexpectedly.
    thread::sleep(Duration::from_secs(45));
}

fn main() {
    let exe = env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    assert!(dir.join("test-only").is_file());
    let args: Vec<_> = env::args().skip(1).collect();
    if args[0] == "--instance" {
        assert_eq!(args[1], "Pie64");
        let port = fs::read_to_string(dir.join("port"))
            .unwrap()
            .parse()
            .unwrap();
        return listen(port);
    }
    if args[0] == "-P" {
        assert_eq!(&args[2..], ["nodaemon", "server"]);
        return listen(args[1].parse().unwrap());
    }
    assert_eq!(&args[..3], ["-H", "127.0.0.1", "-P"]);
    match args[4].as_str() {
        "connect" | "disconnect" => return,
        "-s" => assert_eq!(
            args[5],
            format!(
                "127.0.0.1:{}",
                fs::read_to_string(dir.join("port")).unwrap()
            )
        ),
        _ => panic!("unexpected transport"),
    }
    if args[6] == "get-state" {
        println!("offline");
        return;
    }
    assert_eq!(args[6], "exec-out");
    let (command, _) = args[7].split_once("\nbsd_exit=").unwrap();
    let read = |file: &str| fs::read_to_string(dir.join(file)).unwrap();
    let write = |file: &str, data: &str| fs::write(dir.join(file), data).unwrap();
    match command {
        "getprop sys.boot_completed" => println!("1"),
        "getprop ro.build.version.sdk" => println!("33"),
        "printf BSD_READY" => println!("BSD_READY"),
        "readlink /system/bin/su 2>/dev/null || true" | "pidof magiskd 2>/dev/null || true" => (),
        "getenforce" => println!("Enforcing"),
        "sync" | "svc power shutdown" => (),
        "settings get secure android_id" => println!("{}", read("identity")),
        "pm list packages --user 0" => println!(
            "package:gg.now.ads.service\npackage:com.android.vending\npackage:com.google.android.gms"
        ),
        "dumpsys package 'gg.now.ads.service'" => println!(
            "  User 0: installed=true enabled={}\n  User 0:",
            read("package")
        ),
        "pm disable-user --user 0 'gg.now.ads.service'" => write("package", "3"),
        "pm default-state --user 0 'gg.now.ads.service'" => write("package", "0"),
        "settings get global window_animation_scale" => println!("{}", read("animation")),
        "settings put global window_animation_scale '0.5'" => write("animation", "0.5"),
        "settings delete global window_animation_scale" => write("animation", "null"),
        s if s.starts_with("pm path com.uncube.launcher3") => {
            println!("package:/system/launcher.apk")
        }
        s if s.starts_with("for key in window_animation_scale ") => {
            assert!(!dir.join("packages-only").exists());
            println!(
                "window_animation_scale={}\ntransition_animation_scale=0\nanimator_duration_scale=0.25",
                read("animation")
            );
        }
        _ => panic!("Unexpected fixture command: {command}"),
    }
    println!("\n__BSD_EXIT__:0");
}
