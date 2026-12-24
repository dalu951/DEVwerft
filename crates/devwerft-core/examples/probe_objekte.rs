#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
const SD: &str = r#"
import ctypes, os
from ctypes import wintypes as w
a=ctypes.WinDLL('advapi32',use_last_error=True);k=ctypes.WinDLL('kernel32',use_last_error=True)
class SA(ctypes.Structure): _fields_=[('n',w.DWORD),('sd',ctypes.c_void_p),('i',w.BOOL)]
for base in ['.']+sorted(d for d in os.listdir('.') if d.startswith('q')):
  for i,t in enumerate(['','D:(A;OICI;FA;;;OW)','D:P(A;OICI;FA;;;OW)','D:P(A;OICI;FA;;;WD)','O:BAD:P(A;OICI;FA;;;WD)','D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)']):
    p=ctypes.c_void_p()
    ok=not t or a.ConvertStringSecurityDescriptorToSecurityDescriptorW(w.LPCWSTR(t),1,ctypes.byref(p),None)
    s=SA(ctypes.sizeof(SA),p,0); n=base+'/sd%d%s'%(i,os.environ.get('PROBE_BESITZER',''))
    r=k.CreateDirectoryW(w.LPCWSTR(n),ctypes.byref(s) if t else None); e=ctypes.get_last_error()
    try: open(n+'/x','w').write('x'); q='innen ja'
    except Exception as x: q=type(x).__name__
    print(base,t or 'ohne',r,0 if r else e,q)
  p=base+'/py'+os.environ.get('PROBE_BESITZER','')
  try: os.mkdir(p,0o700); open(p+'/x','w').write('x'); os.remove(p+'/x'); os.rmdir(p); print(base,'PYTHON JA')
  except Exception as x: print(base,'PYTHON',repr(x))
"#;
#[cfg(windows)]
fn main() {
    use devwerft_core::sandbox::{self, Job, Level, Sandbox};
    sandbox::play_role();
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
    println!("STUFE {:?}", sandbox::recheck());
    let run = |script: &str, owner: bool| {
        let args = vec!["-c".to_string(), script.to_string()];
        let job = Job {
            program: "python",
            args: &args,
            workdir: &dir,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        };
        let mut c = places.command(&job, Level::Full).unwrap();
        if owner {
            c.env("PROBE_BESITZER", "b");
        }
        let limit = std::time::Duration::from_secs(30);
        let done = sandbox::finish(c, None, limit, &Default::default()).unwrap();
        println!(
            "LAUF besitzer={owner}: {}\n{}\n{}",
            done.success, done.stdout, done.stderr
        );
    };
    run("print(1)", false);
    let icacls = |args: &[&str]| {
        let out = std::process::Command::new("icacls")
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let rules = icacls(&["."]);
    println!("{rules}");
    // Gruppe und Kennung des Ordners, beide mit (M).
    let who: Vec<String> = rules
        .lines()
        .filter(|l| l.contains("(M)"))
        .map(|l| {
            let name = l
                .trim()
                .trim_start_matches(". ")
                .split(":(")
                .next()
                .unwrap();
            if name.starts_with("S-1") {
                format!("*{name}")
            } else {
                name.to_string()
            }
        })
        .collect();
    println!("{who:?}");
    for (name, rights, keep_owner) in [
        ("q1-voll", "F", true),
        ("q2-ohne-besitzer", "M", false),
        ("q3-voll-ohne-besitzer", "F", false),
        ("q4-wdac", "M,WDAC", true),
        ("q5-dc", "M,DC", true),
    ] {
        std::fs::create_dir(dir.join(name)).unwrap();
        icacls(&[name, "/inheritance:d"]);
        if !keep_owner {
            icacls(&[name, "/remove", "*S-1-3-4"]);
        }
        for w in &who {
            let rights = if rights.contains(',') {
                format!("{w}:(OI)(CI)(RX,W,D,{})", rights.trim_start_matches("M,"))
            } else {
                format!("{w}:(OI)(CI){rights}")
            };
            icacls(&[name, "/grant:r", &rights]);
        }
        println!("{}", icacls(&[name]));
    }
    run(SD, false);
    run(SD, true);
}
