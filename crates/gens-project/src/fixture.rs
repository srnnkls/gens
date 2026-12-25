use crate::term::Term;

pub(crate) fn text(text: &str) -> Term {
    Term::Text(text.to_owned())
}

pub(crate) fn record<const N: usize>(fields: [(&str, Term); N]) -> Term {
    Term::Record(fields.map(|(name, value)| (name.to_owned(), value)).into())
}
