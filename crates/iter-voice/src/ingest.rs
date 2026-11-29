//! Which wikis a closed conversation goes to: the projects it names as a word, else the current
//! project, else none.

/// The projects of `projects` that `text` names as a whole word (any case, a name of several
/// words with any spacing), in the order of `projects`; else `current`; else none. A longer name
/// takes its words first: "home lab" said is not also "lab".
pub fn targets(text: &str, projects: &[String], current: Option<&str>) -> Vec<String> {
    let mut words: Vec<Option<String>> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .filter(|w| !w.is_empty())
        .map(|w| Some(w.to_lowercase()))
        .collect();
    let mut by_length: Vec<(usize, Vec<String>)> = projects
        .iter()
        .enumerate()
        .map(|(i, p)| (i, p.split_whitespace().map(str::to_lowercase).collect()))
        .filter(|(_, w): &(usize, Vec<String>)| !w.is_empty())
        .collect();
    by_length.sort_by_key(|(_, w)| std::cmp::Reverse(w.len()));
    let mut named = vec![false; projects.len()];
    for (i, name) in by_length {
        let n = name.len();
        let mut at = 0;
        while at + n <= words.len() {
            let here = words[at..at + n]
                .iter()
                .zip(&name)
                .all(|(w, x)| w.as_deref() == Some(x.as_str()));
            if here {
                named[i] = true;
                words[at..at + n].iter_mut().for_each(|w| *w = None);
                at += n;
            } else {
                at += 1;
            }
        }
    }
    let found: Vec<String> = projects
        .iter()
        .zip(named)
        .filter(|(_, n)| *n)
        .map(|(p, _)| p.clone())
        .collect();
    match (found.is_empty(), current) {
        (false, _) => found,
        (true, Some(current)) => vec![current.to_string()],
        (true, None) => Vec::new(),
    }
}
