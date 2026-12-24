#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
const SD: &str = r#"
import ctypes, os
from ctypes import wintypes as w
a=ctypes.WinDLL('advapi32',use_last_error=True);k=ctypes.WinDLL('kernel32',use_last_error=True)
class SA(ctypes.Structure): _fields_=[('n',w.DWORD),('sd',ctypes.c_void_p),('i',w.BOOL)]
import subprocess
me=subprocess.run('whoami /user /fo csv /nh',capture_output=True,text=True).stdout.strip().split(',')[-1].strip('"')
print(me)
for i,t in enumerate(['','D:P(A;OICI;FA;;;OW)','D:(A;OICI;FA;;;OW)','D:P(A;OICI;FA;;;WD)','D:P(A;OICI;FA;;;'+me+')','D:P(A;OICI;FA;;;RC)(A;OICI;FA;;;OW)','D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)','D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)(A;OICI;FA;;;WD)','D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;'+me+')']):
    p=ctypes.c_void_p()
    ok=not t or a.ConvertStringSecurityDescriptorToSecurityDescriptorW(w.LPCWSTR(t),1,ctypes.byref(p),None)
    s=SA(ctypes.sizeof(SA),p,0); n='sd%d'%i
    r=k.CreateDirectoryW(w.LPCWSTR(n),ctypes.byref(s) if t else None); e=ctypes.get_last_error()
    try: open(n+'/x','w').write('x'); q='innen ja'
    except Exception as x: q=repr(x)
    print(t or 'ohne',ok,r,e,os.path.isdir(n),q)
"#;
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
        ("cargo", vec!["new", "--vcs", "none", "probe"]),
        ("cargo", vec!["run", "--manifest-path", "probe/Cargo.toml"]),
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
        ("python", vec!["-c", SD]),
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
