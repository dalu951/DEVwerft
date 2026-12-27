//! Kosten und Dauer vorab zeigen, mitzählen und begrenzen (ADR-0111).

use devwerft_core::harness::HarnessKind;
use devwerft_core::history::{BudgetScope, BudgetStop, BudgetUnit};
use devwerft_core::journey::{
    Billing, Builder, Effort, Feature, Journey, Limit, NewJourney, ProductPicture, Span, Tally,
    forecast, forecasts,
};
use devwerft_core::logins::Login;

fn by(billing: Billing) -> Builder {
    Builder {
        harness: HarnessKind::Claude,
        model: None,
        billing,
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

#[test]
fn ohne_erfahrung_gibt_es_eine_grobe_spanne() {
    let guess = forecast(5, &by(Billing::Usage), &[]);
    assert_eq!(guess.learned_from, 0);
    assert_eq!(guess.minutes, Span { from: 40, to: 120 });
    assert_eq!(
        guess.cents,
        Some(Span {
            from: 1_000,
            to: 3_000
        })
    );
    assert_eq!(guess.limit, Limit::Cents(4_500));
}

#[test]
fn mehr_funktionen_dauern_laenger() {
    let all = forecasts(&picture(12), &by(Billing::Usage), &[]);
    assert_eq!(all.len(), 12);
    for pair in all.windows(2) {
        assert!(pair[0].minutes.to <= pair[1].minutes.to);
        assert!(pair[0].cents.unwrap().to < pair[1].cents.unwrap().to);
    }
    // Ein Bild ohne Funktionen ist trotzdem ein Produkt.
    assert_eq!(forecasts(&picture(0), &by(Billing::Plan), &[]).len(), 1);
}

#[test]
fn abo_und_eigenes_modell_zeigen_zeit_statt_dollar() {
    for billing in [Billing::Plan, Billing::Own] {
        let guess = forecast(5, &by(billing), &[built(1, 50, Some(900))]);
        assert_eq!(guess.cents, None);
        assert!(matches!(guess.limit, Limit::Minutes(_)));
    }
    let own = forecast(5, &by(Billing::Own), &[]);
    let plan = forecast(5, &by(Billing::Plan), &[]);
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
        let guess = forecast(5, &builder, &[]);
        assert_eq!(guess.cents, None);
        assert!(matches!(guess.limit, Limit::Minutes(_)));
    }
}

#[test]
fn eigene_produkte_ersetzen_die_grobe_schaetzung() {
    // Fünf Einheiten: 10 Minuten und 2 $ je Einheit.
    let one = forecast(3, &by(Billing::Usage), &[built(1, 50, Some(1_000))]);
    assert_eq!(one.learned_from, 1);
    assert_eq!(one.minutes, Span { from: 30, to: 90 });
    assert_eq!(
        one.cents,
        Some(Span {
            from: 600,
            to: 1_600
        })
    );
    // Mit dem zweiten wird die Spanne enger.
    let earlier = [built(1, 50, Some(1_000)), built(2, 50, Some(1_000))];
    let two = forecast(3, &by(Billing::Usage), &earlier);
    assert_eq!(two.learned_from, 2);
    assert_eq!(
        two.cents,
        Some(Span {
            from: 800,
            to: 1_300
        })
    );
}

#[test]
fn nur_derselbe_agent_mit_demselben_modell_zaehlt() {
    let mut model = built(1, 500, Some(90_000));
    model.tally.as_mut().unwrap().model = Some("claude-opus".into());
    let mut agent = built(2, 500, Some(90_000));
    agent.harness = HarnessKind::OpenCode;
    let mut unfinished = built(3, 500, None);
    unfinished.tally.as_mut().unwrap().first = None;
    let mut old = built(4, 500, None);
    old.tally = None;
    let guess = forecast(3, &by(Billing::Usage), &[model, agent, unfinished, old]);
    assert_eq!(guess.learned_from, 0);
}

#[test]
fn wuensche_vor_der_ersten_fassung_machen_die_naechste_schaetzung_nicht_teurer() {
    let mut wished = built(1, 100, Some(2_000));
    wished.tally.as_mut().unwrap().wishes = 5;
    let guess = forecast(3, &by(Billing::Usage), &[wished]);
    assert_eq!(
        guess.cents,
        Some(Span {
            from: 600,
            to: 1_600
        })
    );
}

#[test]
fn alte_produkte_verdraengen_neue_nicht() {
    let mut earlier: Vec<_> = (10..15).map(|at| built(at, 50, Some(1_000))).collect();
    earlier.insert(0, built(1, 5_000, Some(90_000)));
    let guess = forecast(3, &by(Billing::Usage), &earlier);
    assert_eq!(guess.learned_from, 5);
    assert_eq!(guess.minutes.to, 75);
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
