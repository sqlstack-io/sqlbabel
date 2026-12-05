//! How many arguments a catalogued call grammar takes: a least and, unless it repeats, a most.

/// The fewest arguments a call takes, and the most, `None` when a `...` lets it repeat.
pub(crate) type Arity = (usize, Option<usize>);

/// The argument counts the call `grammar` writes in its first parentheses; none when it writes no parentheses, as a bare `LOCALTIME` does. Commas at the call's own level separate arguments; `[ ]` parts may be left out; `{ a | b }` and `a | b` take one alternative; `...` repeats what it follows. A placeholder, a lower-case word, a literal or a parenthesised part is an argument; a keyword alone and a lone `*` are not, so `COUNT ( * )` takes none.
pub(crate) fn grammar_arity(grammar: &str) -> Arity {
    let Some(open) = grammar.find('(') else {
        return (0, Some(0));
    };
    let tokens = tokens(&grammar[open + 1..]);
    let mut index: usize = 0;
    let span = sequence(&tokens, &mut index);
    let fewest = match span.required || span.fewest > 0 {
        true => span.fewest + 1,
        false => 0,
    };
    let most = match span.any || span.most != Some(0) {
        true => span.most.map(|commas| commas + 1),
        false => Some(0),
    };
    (fewest, most)
}

/// Whether `count` arguments fit one of `arities`.
pub(crate) fn fits_arity(arities: &[Arity], count: usize) -> bool {
    arities
        .iter()
        .any(|(fewest, most)| count >= *fewest && most.is_none_or(|most| count <= most))
}

/// What part of a grammar spells: its fewest and most separating commas, whether every reading writes an argument, and whether some reading does.
#[derive(Clone, Copy)]
struct Span {
    fewest: usize,
    most: Option<usize>,
    required: bool,
    any: bool,
}

const EMPTY: Span = Span {
    fewest: 0,
    most: Some(0),
    required: false,
    any: false,
};

/// The grammar's tokens up to the parenthesis that closes the call: brackets, braces, bars, commas, `...`, parenthesised parts whole, and words.
fn tokens(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut depth: usize = 0;
    let mut quoted: Option<char> = None;
    let flush = |word: &mut String, found: &mut Vec<String>| {
        if !word.trim().is_empty() {
            found.push(word.trim().to_owned());
        }
        word.clear();
    };
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if let Some(quote) = quoted {
            word.push(character);
            if character == quote {
                quoted = None;
            }
            continue;
        }
        match character {
            '\'' | '"' => {
                word.push(character);
                quoted = Some(character);
            }
            '(' => {
                depth += 1;
                word.push(character);
            }
            ')' if depth == 0 => break,
            ')' => {
                depth -= 1;
                word.push(character);
                if depth == 0 {
                    flush(&mut word, &mut found);
                }
            }
            _ if depth > 0 => word.push(character),
            '[' | ']' | '{' | '}' | '|' | ',' => {
                flush(&mut word, &mut found);
                found.push(character.to_string());
            }
            '.' if characters.peek() == Some(&'.') => {
                flush(&mut word, &mut found);
                while characters.peek() == Some(&'.') {
                    characters.next();
                }
                found.push("...".to_owned());
            }
            '…' => {
                flush(&mut word, &mut found);
                found.push("...".to_owned());
            }
            _ if character.is_whitespace() => flush(&mut word, &mut found),
            _ => word.push(character),
        }
    }
    flush(&mut word, &mut found);
    found
}

/// The alternatives from `index` up to a closing `]` or `}` or the end, combined; `index` ends past the closing token.
fn sequence(tokens: &[String], index: &mut usize) -> Span {
    let mut alternatives: Vec<Span> = Vec::new();
    let mut current = EMPTY;
    while let Some(token) = tokens.get(*index) {
        *index += 1;
        match token.as_str() {
            "]" | "}" => break,
            "|" => alternatives.push(std::mem::replace(&mut current, EMPTY)),
            "," => {
                current.fewest += 1;
                current.most = current.most.map(|most| most + 1);
            }
            // `<a> , ...` repeats `<a>`: the comma before `...` adds no required argument.
            "..." => {
                if *index >= 2 && tokens.get(*index - 2).is_some_and(|token| token == ",") {
                    current.fewest = current.fewest.saturating_sub(1);
                }
                current.most = None;
            }
            "[" => {
                let inner = sequence(tokens, index);
                current.most = add(current.most, inner.most);
                current.any |= inner.any;
            }
            "{" => {
                let inner = sequence(tokens, index);
                current.fewest += inner.fewest;
                current.most = add(current.most, inner.most);
                current.required |= inner.required;
                current.any |= inner.any;
            }
            word if writes_argument(word) => {
                current.required = true;
                current.any = true;
            }
            _ => {}
        }
    }
    alternatives.push(current);
    alternatives
        .into_iter()
        .reduce(|left, right| Span {
            fewest: left.fewest.min(right.fewest),
            most: left
                .most
                .zip(right.most)
                .map(|(left, right)| left.max(right)),
            required: left.required && right.required,
            any: left.any || right.any,
        })
        .unwrap_or(EMPTY)
}

fn add(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    Some(left? + right?)
}

/// Whether a word of a call grammar is an argument: a placeholder, a word with a lower-case letter, a literal, a number or a parenthesised part; not a keyword, `=>` or a lone `*`.
fn writes_argument(word: &str) -> bool {
    word.starts_with(['<', '\'', '"', '('])
        || word.chars().any(|character| character.is_ascii_lowercase())
        || word.chars().all(|character| character.is_ascii_digit())
}
