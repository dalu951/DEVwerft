use devwerft_core::sandbox::{self, Job, Level, Sandbox};
fn main() {
    #[cfg(windows)]
    {
        sandbox::play_role();
        let home = dunce::canonicalize(std::env::var_os("USERPROFILE").unwrap()).unwrap();
        let base = home.join("dw-tls");
        let dir = base.join("proj");
        std::fs::create_dir_all(&dir).unwrap();
        let places = Sandbox {
            home,
            settings: base.join("s.json"),
            cache: base.join("cache"),
        };
        sandbox::setup(&base).unwrap();
        println!("{:?}", sandbox::recheck());
        let known = "S-1-5-11,S-1-5-4,S-1-2-0,S-1-2-1,S-1-5-113,S-1-5-64-10,S-1-5-15";
        let system = "S-1-5-18,S-1-5-19,S-1-5-20,S-1-5-32-544,S-1-3-4,S-1-16-8192";
        let all = format!("{known},{system}");
        for (name, set) in [
            ("jetzt", String::new()),
            ("rechte", "rechte".into()),
            ("angemeldet", "S-1-5-11".into()),
            ("bekannt", known.into()),
            ("alles", all.clone()),
            ("alles+rechte", format!("rechte,{all}")),
            ("nur schreiben", "schreib".into()),
            ("ohne kennungen", "frei".into()),
        ] {
            for (program, args) in [
                (
                    "C:/Windows/System32/curl.exe",
                    vec![
                        "-sSI",
                        "-o",
                        "NUL",
                        "-w",
                        "%{http_code}",
                        "https://example.com",
                    ],
                ),
                ("cargo", vec!["search", "serde", "--limit", "1"]),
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
                let mut c = places.command(&job, Level::Full).unwrap();
                c.env("DEVWERFT_PROBE", &set);
                let done = sandbox::finish(
                    c,
                    None,
                    std::time::Duration::from_secs(40),
                    &Default::default(),
                );
                println!("TLS {name} {program}: {done:?}");
            }
        }
    }
}
