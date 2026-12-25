//! A sync decides over the values the files of a project hold.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::Path;

use gens_formats::InMemory;
use gens_outputs::{
    Acquired, Carried, Change, DataFormat, Declaration, Ended, Found, HeldFile, Holds, Kept, Keys,
    Origin, Output, OutputFile, OutputUnit, OutputValues, Places, Planned, Policy, ProjectFile,
    Reach, Refusal, Settle, Source, State, Stop, Sync, SyncStep, TakeStep, TextHash, TextStep,
    UnitSite, Value, Writes, Written, WrittenText, WrittenValues,
};

type TestResult = Result<(), Box<dyn Error>>;

const ROOT: &str = "/project";

fn file(path: &str) -> ProjectFile {
    ProjectFile::parse(path).unwrap()
}

fn keys(text: &str) -> Keys {
    Keys::try_from(text.to_owned()).unwrap()
}

fn origin() -> Origin {
    Origin::new("rust".into(), "rust.lints".to_owned())
}

fn declaration<const N: usize>(files: [(&str, OutputFile); N]) -> Declaration {
    let output = Output {
        origin: origin(),
        reach: Reach::Direct,
        files: files.map(|(path, declared)| (file(path), declared)).into(),
    };
    let places = Places::new(ROOT.as_bytes().try_into().unwrap(), [], []);
    Declaration::combine([output.claims(None)], places).unwrap()
}

/// Strings in a TOML file, by their keys.
fn values<const N: usize>(units: [(&str, &str); N]) -> OutputFile {
    refusing(units, [])
}

/// Strings in a TOML file, by their keys, some refused while their table is crowded.
fn refusing<const N: usize, const M: usize>(
    units: [(&str, &str); N],
    crowded: [&str; M],
) -> OutputFile {
    let enforced = |(unit, text): (&str, &str)| {
        let written = OutputUnit {
            value: Ok(Value::Text(text.to_owned())),
            policy: Policy::Enforce,
            comments: Vec::new(),
            inner: None,
            own: Vec::new(),
            named: None,
        };
        (UnitSite::from(keys(unit)), written)
    };
    let refused = |unit: &str| {
        let refusal = Refusal {
            reason: "the table holds values of its own".to_owned(),
            holds: Holds::WhileCrowded,
        };
        (keys(unit), refusal)
    };
    OutputFile::Values(OutputValues {
        format: DataFormat::Toml,
        units: units.map(enforced).into(),
        containers: BTreeMap::new(),
        refused: crowded.map(refused).into(),
    })
}

/// What a sync comes to, by the plans of its files.
struct Synced<'a> {
    planned: Vec<Planned>,
    step: SyncStep<'a>,
}

/// Syncs a project holding the `held` files, by their paths and texts.
fn sync<'a, const N: usize>(
    declared: &'a Declaration,
    state: &'a State,
    settle: &'a Settle,
    held: [(&str, &str); N],
) -> Result<Synced<'a>, Box<dyn Error>> {
    let root = Path::new(ROOT);
    let files: BTreeMap<ProjectFile, &str> = held.map(|(path, text)| (file(path), text)).into();
    let bytes = |file: &ProjectFile| files.get(file).map(|text| text.as_bytes());
    let sync = Sync::new(declared, state, settle)?;
    let (targets, unwritable) = sync.targets();
    assert_eq!(unwritable, None);
    let (mut planned, mut taken) = (Vec::new(), Vec::new());
    for target in targets {
        let bytes = bytes(&target.file);
        let mut step = sync.take(target);
        let (target, from) = loop {
            match step {
                TakeStep::Look { target, next } => {
                    let file = InMemory::read(root, &target, bytes)?;
                    let offer = file.offer()?;
                    let record = file.adopt(&next.chosen(&offer))?;
                    step = next.recorded(&offer, record)?;
                }
                TakeStep::Done { target, taken } => break (target, taken),
            }
        };
        let plan = InMemory::read(root, &target, bytes)?.plan()?;
        planned.push(plan);
        taken.push(from);
    }
    let texts = sync.texts().filter_map(|whole| {
        let held = bytes(whole.file()).map(|bytes| HeldFile {
            bytes: bytes.to_vec(),
            executable: false,
        });
        match whole.decide(held, settle) {
            TextStep::Decided { planned } => Some(planned),
            TextStep::Find { .. } => None,
        }
    });
    let step = sync.planned(Found {
        planned: planned.clone(),
        texts: texts.collect(),
        taken,
        absent: BTreeSet::new(),
    })?;
    let SyncStep::LookUp { asked, next } = step else {
        return Ok(Synced { planned, step });
    };
    let held = asked.into_iter().map(|asked| {
        let values = gens_formats::held(asked.format, bytes(&asked.file), &asked.units)?;
        Ok((asked.file, values))
    });
    let step = next.found(&held.collect::<Result<_, Box<dyn Error>>>()?)?;
    Ok(Synced { planned, step })
}

/// How a sync ends that writes the values of the `carried` files alone, and every file written
/// whole that is one of them, or needs no write.
fn ended<const N: usize>(
    synced: Synced<'_>,
    carried: [&str; N],
    stopped: Option<Stop>,
) -> Result<Ended, Box<dyn Error>> {
    let SyncStep::Ready { writes, .. } = synced.step else {
        return Err("conflicts".into());
    };
    let Writes { texts, records } = *writes;
    let carried = carried.map(file);
    let planned = synced.planned.into_iter();
    let values = planned.filter(|planned| carried.contains(&planned.file));
    let texts = texts.into_iter();
    Ok(records.ended(Carried {
        values: values
            .map(|planned| (planned.file, planned.record))
            .collect(),
        texts: texts
            .filter(|planned| planned.decision.write().is_none() || carried.contains(&planned.file))
            .collect(),
        stopped,
    })?)
}

fn recorded(state: &State, path: &str) -> Vec<(String, Acquired)> {
    let units = state.values(&file(path)).map(|written| &written.units);
    let units = units.into_iter().flatten();
    units
        .map(|(unit, written)| (unit.to_string(), written.acquired()))
        .collect()
}

fn stop(path: &str) -> Stop {
    Stop::at(file(path), &"read-only file system")
}

#[test]
fn a_stopped_sync_records_what_it_wrote_and_keeps_the_rest_as_it_was() -> TestResult {
    let files = |value| {
        declaration([
            ("a.toml", values([("lints", value)])),
            ("b.toml", values([("lints", value)])),
        ])
    };
    let (first, second) = (files("warn"), files("deny"));
    let (none, leave) = (State::default(), Settle::Leave);
    let everything = ["a.toml", "b.toml"];
    let Ended::Done(before) = ended(sync(&first, &none, &leave, [])?, everything, None)? else {
        return Err("stopped".into());
    };

    let held = [
        ("a.toml", "lints = \"warn\"\n"),
        ("b.toml", "lints = \"warn\"\n"),
    ];
    let synced = || sync(&second, &before, &leave, held);
    let Ended::Stopped {
        recorded: Some(state),
        ..
    } = ended(synced()?, ["a.toml"], Some(stop("b.toml")))?
    else {
        return Err("records nothing".into());
    };
    assert_eq!(state.get(&file("b.toml")), before.get(&file("b.toml")));
    assert_ne!(state.get(&file("a.toml")), before.get(&file("a.toml")));

    assert_eq!(
        ended(synced()?, [], Some(stop("a.toml")))?,
        Ended::Stopped {
            stop: stop("a.toml"),
            recorded: None
        }
    );
    Ok(())
}

#[test]
fn a_file_given_values_after_a_whole_text_keeps_the_record_of_the_text_until_they_are_written()
-> TestResult {
    let text = "[lints]\n";
    let written = WrittenText {
        kept: Kept::Written(TextHash::of(text.as_bytes())),
        origin: origin(),
        registry: None,
        source: Source::Registry,
    };
    let before = State::from_iter([(file("a.toml"), Written::Whole(written))]);
    let declared = declaration([("a.toml", values([("lints.rust", "warn")]))]);
    let synced = || sync(&declared, &before, &Settle::Leave, [("a.toml", text)]);

    let Ended::Done(state) = ended(synced()?, ["a.toml"], None)? else {
        return Err("stopped".into());
    };
    assert_eq!(
        recorded(&state, "a.toml"),
        [("lints.rust".to_owned(), Acquired::Wrote)]
    );
    assert_eq!(
        ended(synced()?, [], Some(stop("a.toml")))?,
        Ended::Stopped {
            stop: stop("a.toml"),
            recorded: None
        }
    );
    Ok(())
}

#[test]
fn what_keep_set_is_recorded_though_another_value_conflicts() -> TestResult {
    let declared = declaration([(
        "a.toml",
        values([("edition", "2024"), ("license", "MIT"), ("name", "gens")]),
    )]);
    let held = [(
        "a.toml",
        "edition = \"2024\"\nlicense = \"MIT\"\nname = \"mine\"\n",
    )];
    let state = State::default();
    for (settle, records) in [
        (Settle::Adopt, None),
        (
            Settle::Keep(BTreeSet::from(["a.toml#edition".parse()?])),
            Some(vec![
                ("edition".to_owned(), Acquired::Adopted),
                ("license".to_owned(), Acquired::Adopted),
            ]),
        ),
    ] {
        let SyncStep::Conflicted {
            changes,
            recorded: state,
        } = sync(&declared, &state, &settle, held)?.step
        else {
            return Err("no conflict".into());
        };
        let left = changes.into_iter().filter(Change::left);
        let left: Vec<String> = left
            .map(|change| change.lined(&BTreeMap::new()).to_string())
            .collect();
        let [left] = &left[..] else {
            return Err(format!("{left:?}").into());
        };
        assert!(left.starts_with("a.toml#name: conflict"), "{left}");
        assert_eq!(state.map(|state| recorded(&state, "a.toml")), records);
    }
    Ok(())
}

#[test]
fn a_crowded_table_refuses_a_value_until_gens_wrote_all_it_holds() -> TestResult {
    let units = [("lints.workspace", "true"), ("lints.rust", "warn")];
    let declared = declaration([("a.toml", refusing(units, ["lints.workspace"]))]);
    let claimed = declared.values(&file("a.toml")).ok_or("no values")?;
    let refuses =
        |last: Option<&WrittenValues>, text: Option<&str>| -> Result<bool, Box<dyn Error>> {
            let crowding = gens_outputs::crowding(claimed);
            let held = gens_formats::held(DataFormat::Toml, text.map(str::as_bytes), &crowding)?;
            Ok(!gens_outputs::refused(claimed, last, &held)?.is_empty())
        };
    assert!(!refuses(None, None)?);
    assert!(!refuses(None, Some("lints.workspace = \"false\"\n"))?);
    assert!(!refuses(None, Some("[package]\nname = \"a\"\n"))?);
    assert!(refuses(None, Some("lints = \"warn\"\n"))?);
    assert!(refuses(None, Some("lints.rust = \"warn\"\n"))?);

    let (leave, state) = (Settle::Leave, State::default());
    let Ended::Done(state) = ended(sync(&declared, &state, &leave, [])?, ["a.toml"], None)? else {
        return Err("stopped".into());
    };
    let last = state.values(&file("a.toml"));
    assert!(!refuses(last, Some("lints.rust = \"warn\"\n"))?);
    assert!(refuses(
        last,
        Some("lints = { rust = \"warn\", clippy = 1 }\n")
    )?);
    Ok(())
}
