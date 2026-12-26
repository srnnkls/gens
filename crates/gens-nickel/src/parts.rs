//! Refuses the fields of a package that `gens.ncl` merges by themselves, as `& loqui.git.hk`.

use std::collections::BTreeSet;
use std::path::Path;

use gens_editor::Report;
use gens_project::{DECLARATION, Entry};
use nickel_lang_core::eval::value::NickelValue;

use crate::error::Result;
use crate::nickel::{self, Nickel};
use crate::outputs::OUTPUTS;
use crate::project;

/// The error naming each field of one of `packages` that `gens.ncl` merges by itself.
pub(crate) fn refusal(
    nickel: &mut Nickel,
    root: &Path,
    packages: &BTreeSet<Entry>,
) -> Result<Option<Report>> {
    let merged = nickel.parse(&root.join(DECLARATION), project::operands)?;
    let refused: Vec<_> = merged
        .into_iter()
        .filter_map(|(entry, at)| {
            let package = entry.holder().filter(|holder| packages.contains(holder))?;
            let at = at.into_opt()?;
            let message = format!(
                "{entry}, merged in {DECLARATION}:{}: a field of {}, not a package; merge {package}",
                nickel.line(at),
                package.path(),
            );
            Some((message, at))
        })
        .collect();
    if refused.is_empty() {
        return Ok(None);
    }
    let lines: Vec<&str> = refused.iter().map(|(line, _)| line.as_str()).collect();
    let text = format!(
        "{DECLARATION} merges fields of packages:\n  {}",
        lines.join("\n  ")
    );
    Ok(Some(nickel.refusals(text, refused)))
}

/// The error that `declaration` holds the `outputs` of a package's field beside its packages, as
/// one merged through a `let` or an imported file leaves them. `outputs` written in `gens.ncl`
/// itself is a setting nothing reads.
pub(crate) fn unnamed(nickel: &mut Nickel, declaration: &NickelValue) -> Option<Report> {
    let declaration = nickel.shallow(declaration.clone()).ok()?;
    nickel::field(&declaration, OUTPUTS)?;
    let at = nickel::name_position(&declaration, OUTPUTS).into_opt();
    let from = match at {
        Some(at) if nickel.file(at).ends_with(DECLARATION) => return None,
        Some(at) => format!(" of {}:{}", nickel.file(at).display(), nickel.line(at)),
        None => String::new(),
    };
    let text = format!(
        "{DECLARATION} merges a field of a package by itself: the outputs{from} belong to no \
         package; merge the whole package, or take the field under its name"
    );
    let refused = at.map(|at| (text.clone(), at));
    Some(nickel.refusals(text, refused))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn refused(declaration: &str) -> TestResult<Option<Report>> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join(DECLARATION), declaration)?;
        let packages = ["git", "python"].map(|name| Entry::of("loqui".into(), name));
        Ok(refusal(
            &mut Nickel::default(),
            dir.path(),
            &packages.into(),
        )?)
    }

    #[test]
    fn a_field_merged_by_itself_is_refused_where_it_is_merged() -> TestResult {
        let report = refused(
            "let loqui = import loqui in\nloqui.git\n& loqui.git.hk\n& loqui.python.hk.hooks",
        )?
        .ok_or("the fields passed")?;
        assert_eq!(
            report.to_string().lines().collect::<Vec<_>>(),
            [
                "gens.ncl merges fields of packages:",
                "  loqui.git.hk, merged in gens.ncl:3: a field of git, not a package; \
                 merge loqui.git",
                "  loqui.python.hk.hooks, merged in gens.ncl:4: a field of python, not a package; \
                 merge loqui.python",
            ]
        );
        let labels = report.findings.iter().flat_map(|finding| &finding.labels);
        let named: Vec<&str> = labels
            .map(|label| &label.file.text[label.span.clone()])
            .collect();
        assert_eq!(named, ["loqui.git.hk", "loqui.python.hk.hooks"]);
        Ok(())
    }

    #[test]
    fn a_field_read_as_a_value_passes() -> TestResult {
        for declaration in [
            "let loqui = import loqui in loqui.git & { hk = loqui.git.hk }",
            "let loqui = import loqui in let hk = loqui.git.hk in loqui.git & { a = hk.steps }",
        ] {
            assert!(refused(declaration)?.is_none(), "{declaration}");
        }
        Ok(())
    }

    #[test]
    fn a_field_whose_outputs_lie_beside_the_packages_is_refused_however_it_is_merged() -> TestResult
    {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("part.ncl"),
            "{\n  v = 1,\n  outputs.\"x.json\" = { v = v },\n}",
        )?;
        let loaded = |declaration: &str| -> TestResult<Option<String>> {
            let main = dir.path().join(DECLARATION);
            fs::write(&main, declaration)?;
            let mut nickel = Nickel::default();
            let declaration = nickel.load(&main)?;
            Ok(unnamed(&mut nickel, &declaration).map(|report| report.to_string()))
        };
        for merged in [
            "let part = import \"part.ncl\" in { a = 1 } & part",
            "{ a = 1 } & ((import \"part.ncl\") | { .. })",
            "{ a = 1 } & (if true then import \"part.ncl\" else {})",
            "std.record.merge_all [{ a = 1 }, import \"part.ncl\"]",
        ] {
            let error = loaded(merged)?.ok_or(merged)?;
            assert!(error.contains("part.ncl:3 belong to no package"), "{error}");
        }
        for passing in [
            "{ part = import \"part.ncl\" }",
            "{ outputs = { a = 1 } }",
            "{ a = 1 } & 2",
        ] {
            assert_eq!(loaded(passing)?, None, "{passing}");
        }
        Ok(())
    }

    #[test]
    fn a_record_below_an_entry_of_a_registrys_own_index_passes() -> TestResult {
        assert!(refused("let deep = import deep in deep.presets.strict")?.is_none());
        Ok(())
    }
}
