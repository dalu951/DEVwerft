//! Kosten und Dauer vorab zeigen, mitzählen und begrenzen (ADR-0111).

use devwerft_core::harness::HarnessKind;
use devwerft_core::history::{BudgetScope, BudgetStop, BudgetUnit};
use devwerft_core::journey::{
    Billing, Builder, Effort, Feature, Forecast, Job, Journey, Limit, NewJourney, ProductPicture,
    Span, Storage, Tally, Thrift, forecast, forecasts,
};
use devwerft_core::logins::Login;

fn by(billing: Billing) -> Builder {
    Builder {
        harness: HarnessKind::Claude,
        model: None,
        billing,
        thrift: Thrift::Thorough,
    }
}

fn picture(features: usize) -> ProductPicture {
    ProductPicture {
        features: vec![Feature::default(); features],
        ..Default::default()
    }
}

/// Ein fertiges Produkt mit drei Funktionen.
fn built(created: i64, minutes: u64, cents: Option<u64>) -> Journey {
    let new = NewJourney {
        project: format!("/p{created}").into(),
        name: "Alt".into(),
        idea: "Alt".into(),
        harness: HarnessKind::Claude,
        language: "de".into(),
        trust: false,
        hooks: false,
        helper: None,
    };
    let mut journey = Journey::new(new, "main", created);
    journey.picture = Some(picture(3));
    let tally = journey.tally.as_mut().unwrap();
    tally.first = Some(Effort {
        seconds: minutes * 60,
        cents,
    });
    journey
}

fn job(parts: u32) -> Job {
    Job {
        parts,
        storage: Storage::Browser,
    }
}

fn guess(parts: u32, billing: Billing, earlier: &[Journey]) -> Forecast {
    forecast(job(parts), &by(billing), earlier, None)
}

/// Wie weit die Spanne auseinanderliegt.
fn width(span: Span) -> f64 {
    span.to as f64 / span.from as f64
}

fn middle(span: Span) -> f64 {
    (span.from as f64 * span.to as f64).sqrt()
}

fn holds(span: Span, value: f64) -> bool {
    (span.from as f64..=span.to as f64).contains(&value)
}

#[test]
fn ohne_erfahrung_gilt_die_faustregel_mit_weiter_spanne() {
    let guess = guess(5, Billing::Usage, &[]);
    assert_eq!((guess.learned_from, guess.judged), (0, 0));
    assert_eq!(guess.minutes, Span { from: 25, to: 120 });
    assert_eq!(
        guess.cents,
        Some(Span {
            from: 600,
            to: 2_500
        })
    );
    assert_eq!(guess.limit, Limit::Cents(3_800));
}

#[test]
fn das_verstehen_der_idee_ist_der_erste_messwert() {
    let probe = |seconds, cents| Some(Effort { seconds, cents });
    let with = |probe| forecast(job(5), &by(Billing::Usage), &[], probe);
    let blind = with(None);
    let usual = with(probe(15, Some(21)));
    assert!(width(usual.minutes) < width(blind.minutes));
    assert!(width(usual.cents.unwrap()) < width(blind.cents.unwrap()));
    let slow = with(probe(45, Some(60)));
    assert!(middle(slow.minutes) > 1.5 * middle(usual.minutes));
    assert!(middle(slow.cents.unwrap()) > 1.5 * middle(usual.cents.unwrap()));
    // Null heißt: nicht gemeldet.
    assert_eq!(with(probe(0, Some(0))), blind);
}

#[test]
fn die_spanne_haette_die_echten_probelaeufe_getroffen() {
    // Bild, dann Planung und fertige Schritte, je Sekunden und Cent (ADR-0111).
    let runs = [
        (
            "Sonnet, 5 Schritte",
            5,
            (13, 21),
            (1_358, 581),
            Billing::Usage,
        ),
        (
            "Sonnet, 8 Schritte",
            8,
            (16, 21),
            (3_758, 1_458),
            Billing::Usage,
        ),
        (
            "eigenes Modell, 8 Schritte",
            8,
            (42, 18),
            (6_811, 0),
            Billing::Own,
        ),
    ];
    for (name, steps, (seconds, cents), actual, billing) in runs {
        let probe = Effort {
            seconds,
            cents: Some(cents),
        };
        // Kein Lauf kam bis zum Abschluss, den rechnet die Schätzung dazu: ein
        // mittlerer Schritt mehr.
        let more = 1.0 + 1.0 / f64::from(steps);
        let guess = forecast(job(steps - 2), &by(billing), &[], Some(probe));
        let minutes = f64::from(actual.0) / 60.0 * more;
        assert!(holds(guess.minutes, minutes), "{name}: {minutes} {guess:?}");
        if let Some(span) = guess.cents {
            let cents = f64::from(actual.1) * more;
            assert!(holds(span, cents), "{name}: {cents} {guess:?}");
        }
        assert!(width(guess.minutes) < 3.5, "{name}: {guess:?}");
    }
}

/// Der vierte und fünfte Lauf (ADR-0111): fünf Funktionen, sechs Schritte.
/// Gemini CLI nennt keinen Preis.
#[test]
fn die_zeit_der_probebauten_mit_gemini_lag_in_der_spanne() {
    let gemini = Builder {
        harness: HarnessKind::Gemini,
        ..by(Billing::Unknown)
    };
    for (probe, to, took) in [
        // Unfertig: bis zum letzten Schritt 74 Minuten, mit einem weiteren rund 86.
        (49, 210, [74.0, 86.0]),
        // Fertig: 79 Minuten bis zum letzten Schritt, 121 mit aller Nacharbeit.
        (39, 180, [79.0, 121.0]),
    ] {
        let probe = Effort {
            seconds: probe,
            cents: None,
        };
        let guess = forecast(job(5), &gemini, &[], Some(probe));
        assert_eq!((guess.minutes.from, guess.minutes.to), (60, to));
        assert!(guess.cents.is_none());
        assert!(took.iter().all(|minutes| holds(guess.minutes, *minutes)));
    }
}

#[test]
fn mehr_funktionen_dauern_laenger() {
    let with = |features| {
        let mut journey = built(1, 1, None);
        journey.picture = Some(picture(features));
        forecasts(&journey, &by(Billing::Usage), &[])
    };
    let all = with(12);
    assert_eq!(all.len(), 12);
    for pair in all.windows(2) {
        assert!(pair[0].minutes.to <= pair[1].minutes.to);
        assert!(pair[0].cents.unwrap().to < pair[1].cents.unwrap().to);
    }
    // Ein Bild ohne Funktionen ist trotzdem ein Produkt.
    assert_eq!(with(0).len(), 1);
}

#[test]
fn abo_und_eigenes_modell_zeigen_zeit_statt_dollar() {
    for billing in [Billing::Plan, Billing::Own] {
        let guess = guess(5, billing, &[built(1, 50, Some(900))]);
        assert_eq!(guess.cents, None);
        assert!(matches!(guess.limit, Limit::Minutes(_)));
    }
    let own = guess(5, Billing::Own, &[]);
    let plan = guess(5, Billing::Plan, &[]);
    assert!(
        own.minutes.to > plan.minutes.to,
        "eigene Modelle sind oft langsamer"
    );
}

#[test]
fn unbekannte_preise_werden_nicht_erfunden() {
    let codex = Builder {
        harness: HarnessKind::Codex,
        ..by(Billing::Usage)
    };
    let other = Builder {
        model: Some("glm-5".into()),
        ..by(Billing::Usage)
    };
    for builder in [codex, other] {
        let guess = forecast(job(5), &builder, &[], None);
        assert_eq!(guess.cents, None);
        assert!(matches!(guess.limit, Limit::Minutes(_)));
        // Hat der Agent beim Verstehen der Idee einen Preis gemeldet, gibt es einen Anhalt.
        let probe = Effort {
            seconds: 15,
            cents: Some(4),
        };
        let cents = forecast(job(5), &builder, &[], Some(probe)).cents.unwrap();
        assert!(cents.to < 1_500, "{cents:?}");
    }
}

#[test]
fn eine_fehlschaetzung_rueckt_die_naechste_zurecht() {
    let before = guess(3, Billing::Usage, &[]);
    // Doppelt so lang und teuer wie erwartet.
    let minutes = (2.0 * middle(before.minutes)) as u64;
    let cents = (2.0 * middle(before.cents.unwrap())) as u64;
    let past: Vec<_> = (1..=4).map(|at| built(at, minutes, Some(cents))).collect();
    let mut last = middle(before.minutes);
    for count in 1..=4 {
        let after = guess(3, Billing::Usage, &past[..count]);
        assert_eq!(after.learned_from, count);
        assert!(middle(after.minutes) >= last, "{count}: {after:?}");
        assert!(holds(after.minutes, minutes as f64));
        assert!(holds(after.cents.unwrap(), cents as f64));
        last = middle(after.minutes);
    }
    assert!(last > 1.6 * middle(before.minutes));
}

#[test]
fn treffer_machen_die_spanne_enger_und_streuung_weiter() {
    let steady: Vec<_> = (1..=6).map(|at| built(at, 40, Some(800))).collect();
    let jumpy: Vec<_> = (1..=6)
        .map(|at| built(at, if at % 2 == 0 { 15 } else { 110 }, Some(800)))
        .collect();
    let none = width(guess(3, Billing::Usage, &[]).minutes);
    let calm = width(guess(3, Billing::Usage, &steady).minutes);
    let wild = width(guess(3, Billing::Usage, &jumpy).minutes);
    assert!(calm < 2.2 && calm < none, "{calm} {none}");
    assert!(wild > 1.5 * calm, "{wild} {calm}");
}

#[test]
fn andere_agenten_zaehlen_wenig_und_nie_beim_preis() {
    let mut model = built(1, 500, Some(90_000));
    model.tally.as_mut().unwrap().model = Some("claude-opus".into());
    let mut agent = built(2, 500, Some(90_000));
    agent.harness = HarnessKind::OpenCode;
    let mut unfinished = built(3, 500, None);
    unfinished.tally.as_mut().unwrap().first = None;
    let mut old = built(4, 500, None);
    old.tally = None;
    let blind = guess(3, Billing::Usage, &[]);
    let after = guess(3, Billing::Usage, &[model.clone(), agent, unfinished, old]);
    assert_eq!(after.learned_from, 0);
    assert_eq!(after.cents, blind.cents);
    assert!(after.minutes.to > blind.minutes.to);
    let same = guess(3, Billing::Usage, &[built(5, 500, None)]);
    assert!(middle(same.minutes) > middle(after.minutes));
    // Ein eigenes Modell sagt nichts über eines beim Anbieter.
    model.tally.as_mut().unwrap().forecast = Some(guess(3, Billing::Own, &[]));
    assert_eq!(guess(3, Billing::Usage, &[model]).minutes, blind.minutes);
}

#[test]
fn wuensche_vor_der_ersten_fassung_machen_die_naechste_schaetzung_nicht_teurer() {
    let plain = built(1, 100, Some(2_000));
    let mut wished = plain.clone();
    wished.tally.as_mut().unwrap().wishes = 5;
    let [plain, wished] = [plain, wished].map(|j| guess(3, Billing::Usage, &[j]));
    assert!(wished.cents.unwrap().to < plain.cents.unwrap().to);
}

#[test]
fn alte_produkte_verdraengen_neue_nicht() {
    let recent: Vec<_> = (10..18).map(|at| built(at, 50, Some(1_000))).collect();
    let mut all = recent.clone();
    all.insert(0, built(1, 5_000, Some(90_000)));
    assert_eq!(
        guess(3, Billing::Usage, &all),
        guess(3, Billing::Usage, &recent)
    );
}

#[test]
fn die_trefferquote_vergleicht_schaetzung_und_ergebnis() {
    let with = |created, minutes, cents, wishes| {
        let mut journey = built(created, minutes, cents);
        let tally = journey.tally.as_mut().unwrap();
        tally.wishes = wishes;
        tally.forecast = Some(Forecast {
            minutes: Span { from: 30, to: 60 },
            cents: Some(Span {
                from: 500,
                to: 1_000,
            }),
            ..guess(3, Billing::Usage, &[])
        });
        journey
    };
    let earlier = [
        with(1, 45, Some(800), 0),
        with(2, 90, Some(800), 0),
        with(3, 45, Some(1_200), 0),
        with(4, 45, None, 0),
        // Mit späteren Wünschen lässt es sich nicht mehr vergleichen.
        with(5, 45, Some(800), 2),
    ];
    let guess = guess(3, Billing::Usage, &earlier);
    assert_eq!((guess.learned_from, guess.judged, guess.hits), (5, 4, 2));
}

#[test]
fn die_aussicht_folgt_dem_eigenen_tempo() {
    let start = guess(6, Billing::Usage, &[]);
    let mut tally = Tally {
        forecast: Some(start.clone()),
        ..Tally::default()
    };
    assert_eq!(tally.outlook(8), None, "noch kein Schritt fertig");
    // Zweiter Probelauf: Aufwand nach jedem fertigen Schritt.
    let run = [
        (316, 146),
        (574, 248),
        (990, 422),
        (1_459, 608),
        (1_852, 756),
        (2_094, 862),
        (2_600, 1_069),
        (3_758, 1_458),
    ];
    let mut widths = Vec::new();
    for (done, (seconds, cents)) in (1..).zip(run) {
        tally.steps = done;
        tally.reached = Some(Effort {
            seconds,
            cents: Some(cents),
        });
        let outlook = tally.outlook(8 - done).unwrap();
        // Dazu der Abschluss, wie oben ein mittlerer Schritt.
        let (minutes, dollars) = (3_758.0 / 60.0 * 1.125, 1_458.0 * 1.125);
        assert!(holds(outlook.minutes, minutes), "{done}: {outlook:?}");
        assert!(
            holds(outlook.cents.unwrap(), dollars),
            "{done}: {outlook:?}"
        );
        widths.push(width(outlook.minutes));
    }
    assert!(widths[7] < 1.3 && widths[7] < widths[0], "{widths:?}");
    tally.first = Some(Effort::default());
    assert_eq!(tally.outlook(0), None, "fertig");
}

#[test]
fn die_grenze_haelt_den_bau_an_und_danach_nicht_mehr() {
    let spent = |minutes: u64, cents| Effort {
        seconds: minutes * 60,
        cents,
    };
    let mut tally = Tally::default();
    assert_eq!(tally.check(spent(9_999, Some(99_999))), Ok(()));
    tally.limit = Some(Limit::Cents(500));
    assert_eq!(tally.check(spent(9_999, None)), Ok(()));
    assert_eq!(tally.check(spent(1, Some(499))), Ok(()));
    let Err(BudgetStop::Exceeded(block)) = tally.check(spent(1, Some(612))) else {
        panic!("hält nicht an");
    };
    assert_eq!(
        (block.scope, block.unit),
        (BudgetScope::Product, BudgetUnit::Usd)
    );
    assert_eq!((block.spent, block.limit), (6.12, 5.0));
    assert_eq!(
        BudgetStop::Exceeded(block).to_string(),
        "Die Grenze für dieses Produkt ist erreicht (6.12 $ von 5.00 $)."
    );
    tally.limit = Some(Limit::Minutes(90));
    assert_eq!(tally.check(spent(89, Some(9_999))), Ok(()));
    assert_eq!(
        tally.check(spent(90, None)).unwrap_err().to_string(),
        "Die Grenze für dieses Produkt ist erreicht (90 von 90 Minuten)."
    );
    tally.first = Some(Effort::default());
    assert_eq!(tally.check(spent(900, None)), Ok(()), "Pflege läuft weiter");
}

#[test]
fn eine_grenze_von_null_ist_keine() {
    assert!(Limit::Cents(0).check().is_err());
    assert!(Limit::Minutes(0).check().is_err());
    assert_eq!(Limit::Minutes(30).check(), Ok(Limit::Minutes(30)));
}

#[test]
fn jede_anmeldung_hat_eine_abrechnung() {
    assert_eq!(Billing::from(Login::ApiKey), Billing::Usage);
    assert_eq!(Billing::from(Login::ClaudePlan), Billing::Plan);
    assert_eq!(Billing::from(Login::OwnServer), Billing::Own);
    assert_eq!(Billing::from(Login::Unknown), Billing::Unknown);
}

#[test]
fn ausgewogen_verspricht_nichts_und_lernt_getrennt() {
    let sparing = Builder {
        thrift: Thrift::Balanced,
        ..by(Billing::Usage)
    };
    let as_built = |mut journey: Journey, mixed| {
        let tally = journey.tally.as_mut().unwrap();
        tally.thrift = Thrift::Balanced;
        tally.mixed = mixed;
        journey
    };
    // Ohne eigene Erfahrung bleibt die Mitte, nur die Spanne wird weiter.
    let thorough = guess(5, Billing::Usage, &[]);
    let untried = forecast(job(5), &sparing, &[], None);
    assert!(untried.untried && !thorough.untried);
    assert!(untried.minutes.from <= thorough.minutes.from);
    assert!(untried.minutes.to > thorough.minutes.to);
    assert!(untried.cents.unwrap().to > thorough.cents.unwrap().to);

    // Gründlich gebaute sagen etwas, aber nicht alles.
    let old = built(1, 60, Some(900));
    let still = forecast(job(3), &sparing, std::slice::from_ref(&old), None);
    assert!(still.untried);
    let own = forecast(job(3), &sparing, &[as_built(old.clone(), false)], None);
    assert!(!own.untried);
    assert_eq!(
        own.minutes,
        guess(3, Billing::Usage, std::slice::from_ref(&old)).minutes
    );
    // Mitten im Bau umgestellt zählt für keine der beiden ganz.
    let mixed = forecast(job(3), &sparing, &[as_built(old, true)], None);
    assert!(mixed.untried);
}

#[test]
fn eine_andere_wahl_mitten_im_bau_wird_vermerkt() {
    let mut journey = built(1, 60, Some(900));
    journey.choose(Thrift::Balanced);
    let mixed = |j: &Journey| j.tally.as_ref().unwrap().mixed;
    assert!(!mixed(&journey), "die erste Fassung war schon fertig");
    let tally = journey.tally.as_mut().unwrap();
    tally.first = None;
    tally.forecast = Some(guess(3, Billing::Usage, &[]));
    journey.choose(Thrift::Balanced);
    assert!(!mixed(&journey), "keine Änderung");
    journey.choose(Thrift::Thorough);
    assert!(mixed(&journey));
}
