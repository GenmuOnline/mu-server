//! Check all name alternatives against the fixed-width field before accepting clients.

use protocol::TextEncoding;
use regex_syntax::hir::{Class, Hir, HirKind, Look};

pub(super) fn fits(pattern: &str, encoding: TextEncoding, bytes: usize) -> bool {
    let Ok(expression) = regex_syntax::parse(pattern) else {
        return false;
    };
    let properties = expression.properties();
    if !properties.look_set_prefix().contains(Look::Start) || !properties.look_set_suffix().contains(Look::End) {
        return false;
    }
    let maximum = match encoding {
        TextEncoding::Utf8 => properties.maximum_len(),
        TextEncoding::Ascii | TextEncoding::Windows1252 => single_byte_length(&expression, encoding),
    };
    maximum.is_some_and(|length| length <= bytes)
}

fn single_byte_length(expression: &Hir, encoding: TextEncoding) -> Option<usize> {
    match expression.kind() {
        HirKind::Empty | HirKind::Look(_) => Some(0),
        HirKind::Literal(literal) => {
            let text = std::str::from_utf8(&literal.0).ok()?;
            Some(encoding.encode(text)?.len())
        }
        HirKind::Class(class) => class_fits(class, encoding).then_some(1),
        HirKind::Capture(group) => single_byte_length(&group.sub, encoding),
        HirKind::Repetition(repetition) => {
            let count = usize::try_from(repetition.max?).ok()?;
            single_byte_length(&repetition.sub, encoding)?.checked_mul(count)
        }
        HirKind::Concat(parts) => parts.iter().try_fold(0_usize, |total, part| {
            total.checked_add(single_byte_length(part, encoding)?)
        }),
        HirKind::Alternation(options) => options.iter().try_fold(0_usize, |longest, option| {
            Some(longest.max(single_byte_length(option, encoding)?))
        }),
    }
}

fn class_fits(class: &Class, encoding: TextEncoding) -> bool {
    match class {
        Class::Bytes(bytes) => bytes.is_ascii(),
        Class::Unicode(letters) => {
            letters.is_ascii()
                || letters.iter().all(|range| {
                    (range.start()..=range.end())
                        .all(|letter| encoding.encode(letter.encode_utf8(&mut [0; 4])).is_some())
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fits;
    use protocol::TextEncoding::{Ascii, Utf8, Windows1252};

    #[test]
    fn the_name_limit_is_in_encoded_bytes() {
        assert!(fits("^[A-Za-z0-9]{3,10}$", Ascii, 10));
        assert!(!fits("^[A-Za-z0-9]{3,11}$", Windows1252, 10));
        assert!(fits("^[a-zñ]{1,10}$", Windows1252, 10));
        assert!(!fits("^[a-zñ]{1,10}$", Utf8, 10));
        assert!(fits("^ñ{1,5}$", Utf8, 10));
    }

    #[test]
    fn an_unbounded_name_does_not_fit_a_fixed_field() {
        assert!(!fits("^[a-z]+$", Ascii, 10));
        assert!(!fits("[a-z]{1,5}", Ascii, 10));
    }

    #[test]
    fn every_alternative_must_fit_even_inside_a_repeated_group() {
        assert!(fits(r"\A(?:Ab|[A-Z][0-9]){1,5}\z", Ascii, 10));
        assert!(fits("^(É|ab){4}ñ?$", Utf8, 10));
        assert!(!fits("^(É|ab){4}界?$", Utf8, 10));
        assert!(!fits("^(abc|[A-Z]{11})$", Windows1252, 10));
        assert!(fits("^(Águila|[a-z]{1,9})ñ$", Windows1252, 10));
        assert!(!fits("^(Águila|[a-z]{1,9})ñ$", Utf8, 10));
    }

    #[test]
    fn an_anchor_on_only_one_branch_or_line_cannot_bound_a_name() {
        assert!(!fits("^Alice|Bob$", Utf8, 10));
        assert!(!fits("(?m)^[a-z]{1,10}$", Ascii, 10));
        assert!(!fits("^a{2,}$", Utf8, 10));
    }

    #[test]
    fn the_server_must_be_able_to_write_every_allowed_letter() {
        assert!(fits("^[ÄäÉñß]{1,10}$", Windows1252, 10));
        assert!(!fits("^[ÄäÉñß]{1,10}$", Ascii, 10));
        assert!(!fits("^[A-Z界]{1,10}$", Windows1252, 10));
        assert!(!fits("^(Jo|李)$", Windows1252, 10));
    }
}
