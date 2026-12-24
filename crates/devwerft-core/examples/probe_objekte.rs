#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    use devwerft_core::sandbox::{self, Job, Level, Sandbox};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::Authorization::*;
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    #[repr(C)]
    struct Oa {
        len: u32,
        root: HANDLE,
        name: *const UNICODE_STRING,
        attr: u32,
        sd: *const std::ffi::c_void,
        q: *const std::ffi::c_void,
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtOpenDirectoryObject(h: *mut HANDLE, a: u32, o: *const Oa) -> i32;
    }
    sandbox::play_role();
    if std::env::args().nth(1).as_deref() == Some("warte") {
        std::thread::sleep(std::time::Duration::from_secs(20));
        return;
    }
    let mut session = 0;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    println!("SITZUNG {session}");
    let who = std::process::Command::new("whoami")
        .arg("/logonid")
        .output()
        .unwrap();
    println!("ANMELDUNG {}", String::from_utf8_lossy(&who.stdout));
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    for path in [
        format!(r"\Sessions\{session}\BaseNamedObjects"),
        format!(r"\Sessions\{session}\BaseNamedObjects\Restricted"),
        format!(r"\Sessions\BNOLINKS\{session}"),
        r"\BaseNamedObjects".into(),
        r"\BaseNamedObjects\Restricted".into(),
    ] {
        let mut text = wide(&path);
        let name = UNICODE_STRING {
            Length: (text.len() * 2 - 2) as u16,
            MaximumLength: (text.len() * 2) as u16,
            Buffer: text.as_mut_ptr(),
        };
        let oa = Oa {
            len: size_of::<Oa>() as u32,
            root: std::ptr::null_mut(),
            name: &name,
            attr: 0x40,
            sd: std::ptr::null(),
            q: std::ptr::null(),
        };
        for access in [0x20000u32, 0x60000, 0xF, 0xF000F] {
            let mut h: HANDLE = std::ptr::null_mut();
            let status = unsafe { NtOpenDirectoryObject(&mut h, access, &oa) };
            println!("OFFEN {path} {access:x}: {status:x}");
            if access == 0x20000 && status >= 0 {
                unsafe {
                    let mut sd = std::ptr::null_mut();
                    let code = GetSecurityInfo(
                        h,
                        SE_KERNEL_OBJECT,
                        DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut sd,
                    );
                    let mut out = std::ptr::null_mut();
                    let mut n = 0;
                    ConvertSecurityDescriptorToStringSecurityDescriptorW(
                        sd,
                        SDDL_REVISION_1,
                        DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION,
                        &mut out,
                        &mut n,
                    );
                    if !out.is_null() {
                        let s = std::slice::from_raw_parts(out, n as usize);
                        println!("REGELN {code} {}", String::from_utf16_lossy(s));
                    }
                }
            }
        }
    }
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        #[repr(C)]
        struct Iso { on: i32, name: [u16; 136] }
        let mut iso = Iso { on: 1, name: [0; 136] };
        for (i, c) in "dwprobe".encode_utf16().enumerate() { iso.name[i] = c; }
        let mut size = 0;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
        let mut list = vec![0u64; size / 8 + 1];
        InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), 1, 0, &mut size);
        println!("ATTRIBUT {}", UpdateProcThreadAttribute(list.as_mut_ptr().cast(), 0, 0x20013, std::ptr::from_ref(&iso).cast(), size_of::<Iso>(), std::ptr::null_mut(), std::ptr::null()));
        let mut start = STARTUPINFOEXW::default();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.lpAttributeList = list.as_mut_ptr().cast();
        let mut got = PROCESS_INFORMATION::default();
        let mut line = wide(&format!("\"{}\" warte", std::env::current_exe().unwrap().display()));
        let ok = CreateProcessW(std::ptr::null(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, EXTENDED_STARTUPINFO_PRESENT, std::ptr::null(), std::ptr::null(), std::ptr::from_ref(&start).cast(), &mut got);
        println!("KIND {ok} {}", std::io::Error::last_os_error());
        std::thread::sleep(std::time::Duration::from_secs(2));
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn NtQueryDirectoryObject(h: HANDLE, b: *mut u8, n: u32, one: u8, restart: u8, ctx: *mut u32, len: *mut u32) -> i32;
            fn NtOpenSymbolicLinkObject(h: *mut HANDLE, a: u32, o: *const Oa) -> i32;
            fn NtQuerySymbolicLinkObject(h: HANDLE, t: *mut UNICODE_STRING, n: *mut u32) -> i32;
        }
        for path in [format!(r"\Sessions\{session}\BaseNamedObjects\dwprobe"), r"\BaseNamedObjects\dwprobe".into(), format!(r"\Sessions\{session}\BaseNamedObjects"), r"\BaseNamedObjects".into(), format!(r"\Sessions\{session}")] {
            let open = |path: &str, link: bool| {
                let mut text = wide(path);
                let name = UNICODE_STRING { Length: (text.len() * 2 - 2) as u16, MaximumLength: (text.len() * 2) as u16, Buffer: text.as_mut_ptr() };
                let oa = Oa { len: size_of::<Oa>() as u32, root: std::ptr::null_mut(), name: &name, attr: 0x40, sd: std::ptr::null(), q: std::ptr::null() };
                let mut h: HANDLE = std::ptr::null_mut();
                let s = if link { NtOpenSymbolicLinkObject(&mut h, 1, &oa) } else { NtOpenDirectoryObject(&mut h, 0x20003, &oa) };
                (h, s)
            };
            let (h, s) = open(&path, false);
            println!("ORDNER {path} {s:x}");
            if s < 0 { continue; }
            let mut sd = std::ptr::null_mut();
            GetSecurityInfo(h, SE_KERNEL_OBJECT, DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), &mut sd);
            let mut out = std::ptr::null_mut();
            let mut n = 0;
            ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION, &mut out, &mut n);
            if !out.is_null() { println!("  {}", String::from_utf16_lossy(std::slice::from_raw_parts(out, n as usize))); }
            let mut ctx = 0;
            let mut restart = 1;
            let mut buf = vec![0u64; 512];
            loop {
                let mut len = 0;
                if NtQueryDirectoryObject(h, buf.as_mut_ptr().cast(), 4096, 1, restart, &mut ctx, &mut len) != 0 { break; }
                restart = 0;
                let two = &*buf.as_ptr().cast::<[UNICODE_STRING; 2]>();
                let t = |u: &UNICODE_STRING| String::from_utf16_lossy(std::slice::from_raw_parts(u.Buffer, u.Length as usize / 2));
                let (a, b) = (t(&two[0]), t(&two[1]));
                if b == "SymbolicLink" {
                    let (l, _) = open(&format!("{path}\\{a}"), true);
                    let mut space = [0u16; 512];
                    let mut u = UNICODE_STRING { Length: 0, MaximumLength: 1024, Buffer: space.as_mut_ptr() };
                    NtQuerySymbolicLinkObject(l, &mut u, std::ptr::null_mut());
                    println!("  LINK {a} -> {}", t(&u));
                } else if b == "Directory" || path.contains("dwprobe") { println!("  {b} {a}"); }
            }
        }
    }
    let home = dunce::canonicalize(std::env::var_os("USERPROFILE").unwrap()).unwrap();
    let base = home.join("dw-obj");
    let dir = base.join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let places = Sandbox {
        home,
        settings: base.join("s.json"),
        cache: base.join("cache"),
    };
    sandbox::setup(&base).unwrap();
    std::fs::write(dir.join("go.mod"), "module x\n\ngo 1.20\n").unwrap();
    println!("STUFE {:?}", sandbox::recheck());
    let ps = "foreach ($n in 'dw1','Local\\dw2','Global\\dw3') { try { $c=$false; $m=New-Object Threading.Mutex($false,$n,[ref]$c); \"$n neu=$c\" } catch { \"$n $($_.Exception.InnerException.Message)\" } }";
    let dump = "import faulthandler,sys,runpy;faulthandler.dump_traceback_later(15,exit=True);";
    let pip = format!(
        "{dump}sys.argv=['pip','download','--no-deps','-d','pp','idna'];runpy.run_module('pip',run_name='__main__')"
    );
    let wmi = format!("{dump}import platform;print(platform.uname())");
    for (program, args) in [
        ("powershell", vec!["-NoProfile", "-Command", ps]),
        ("python", vec!["-c", "print(1)"]),
        ("python", vec!["-c", &wmi]),
        ("python", vec!["-c", &pip]),
        (
            "python",
            vec!["-c", "import multiprocessing as m;print(m.Lock())"],
        ),
        ("rustc", vec!["--print", "cfg"]),
        (
            "cmd",
            vec![
                "/c",
                "powershell -NoProfile -Command \"$c=$false; $m=New-Object Threading.Mutex($false,'enkel',[ref]$c); $c\"",
            ],
        ),
        (
            "python",
            vec![
                "-c",
                "import tempfile,os\nt=tempfile.gettempdir()\nprint(t,os.access(t,os.W_OK))\nfor d in (t,'.'):\n for m in (0o777,0o700):\n  p=os.path.join(d,'dw'+oct(m)[2:])\n  try:\n   os.mkdir(p,m);print('ja',p)\n   open(p+'/x','w').write('x');print('innen ja')\n  except Exception as e: print(repr(e))",
            ],
        ),
        (
            "powershell",
            vec![
                "-NoProfile",
                "-Command",
                "icacls $env:TEMP; icacls $env:TEMP\\dw700; icacls dw700",
            ],
        ),
        (
            "dotnet",
            vec!["new", "console", "-o", "app", "--no-restore"],
        ),
        (
            "C:/Program Files/Git/bin/bash.exe",
            vec!["-c", "echo eins | cat"],
        ),
        ("go", vec!["get", "golang.org/x/text@v0.14.0"]),
    ] {
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        let job = Job {
            program,
            args: &args,
            workdir: &dir,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        };
        let c = places.command(&job, Level::Full).unwrap();
        let done = sandbox::finish(
            c,
            None,
            std::time::Duration::from_secs(30),
            &Default::default(),
        )
        .unwrap();
        println!(
            "LAUF {program} {args:?}: {}\n{}\n{}",
            done.success, done.stdout, done.stderr
        );
    }
}
