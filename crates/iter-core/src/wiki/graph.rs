//! Builds the graph from the markdown and answers questions about it.
//! A [`Level`] is an organization's, project's or task's directory; the caller picks the levels in scope, the ontology does the rest.

use super::frontmatter::{self, Front};
use super::ontology::{LevelKind, NODE, NS, Ontology, Place, Rules, ns};
use crate::error::{IterError, Result};
use crate::notes::parse_date;
use crate::text::percent_encode;
use oxigraph::io::RdfFormat;
use oxigraph::model::vocab::{rdf, rdfs};
use oxigraph::model::{GraphName, GraphNameRef, Literal, NamedNode, NamedOrBlankNode, Quad, Term};
use oxigraph::sparql::{QueryResults, SparqlEvaluator};
use oxigraph::store::Store;
use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Level {
    pub kind: LevelKind,
    /// Unique among levels; prefix of node ids from other levels (`acme.app:wiki/concepts/x`).
    pub label: String,
    pub title: String,
    pub dir: PathBuf,
    pub parent: Option<usize>,
}

#[derive(Debug)]
pub struct Node {
    pub iri: NamedNode,
    pub level: usize,
    /// Path in the level's directory, no `.md`, `/`-separated.
    pub rel: String,
    pub class: NamedNode,
    pub path: PathBuf,
    pub title: String,
    /// Only for a page whose front matter parses.
    pub front: Option<Front>,
    pub front_error: Option<String>,
    pub links: Vec<String>,
    pub modified: Option<SystemTime>,
}

impl Node {
    /// What the page writes as `(via, property, target)`: its front matter relations (`via` is the key)
    /// and its body links (`via` is `[[link]]`, the property `iter:ref`).
    pub(super) fn written<'a>(
        &'a self,
        onto: &'a Ontology,
    ) -> impl Iterator<Item = (&'a str, NamedNode, &'a String)> + 'a {
        let relations =
            (self.front.iter().flat_map(|f| &f.relations)).flat_map(|(key, targets)| {
                let prop = onto.relation(key);
                targets
                    .iter()
                    .filter_map(move |t| Some((key.as_str(), prop?.clone(), t)))
            });
        relations.chain(self.links.iter().map(|l| ("[[link]]", ns("ref"), l)))
    }
}

#[derive(Debug, PartialEq)]
pub struct Dangling {
    pub from: usize,
    /// The front matter key, or `[[link]]` for a body link.
    pub via: String,
    pub target: String,
}

/// A task of a project in scope, as a node of its own (task 340): `iter:Task`, its name,
/// `iter:in` its project's level and `iter:status` what it is doing now. It comes from the
/// database, not from a folder, so a project scope shows its tasks without reading their
/// (private) folders.
#[derive(Clone, Debug)]
pub struct TaskFact {
    /// The node's label, as a task level's: `<project label>.task-<id>`.
    pub label: String,
    pub title: String,
    /// The level of its project.
    pub project: usize,
    /// A [`crate::models::TaskState`] word.
    pub status: String,
}

pub struct Wiki {
    pub levels: Vec<Level>,
    pub tasks: Vec<TaskFact>,
    pub nodes: Vec<Node>,
    pub dangling: Vec<Dangling>,
    pub ontology: Ontology,
    store: Store,
    index: HashMap<(usize, String), usize>,
    by_iri: HashMap<String, usize>,
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Table {
    pub vars: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Table(Table),
    Boolean(bool),
    Triples(String),
}

const PREFIXES: &str = "PREFIX iter: <urn:iter:ns:>\n\
    PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
    PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>\n\
    PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
    PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>\n";

fn failed(e: impl Display) -> IterError {
    crate::error::failed(e.to_string())
}

/// `s` as an IRI path part: all but letters, digits and `-._~/` percent-encoded.
fn encode(s: &str) -> String {
    percent_encode(s, b"-._~/")
}

pub(super) fn level_iri(label: &str) -> NamedNode {
    NamedNode::new_unchecked(format!("{NODE}{}", encode(label)))
}

fn node_iri(label: &str, rel: &str) -> NamedNode {
    NamedNode::new_unchecked(format!("{NODE}{}/{}", encode(label), encode(rel)))
}

/// The files an ontology place holds, as `(path, id in the level)` sorted by id. A folder that
/// leaves the level holds none: it would read (and, through a move, rewrite) files that are not the wiki's.
fn files_of(dir: &Path, folder: &str) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = if folder == "." {
        // the root holds notes of days; any other file there is not ours
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries
            .filter(|e| !e.file_type().is_ok_and(|t| t.is_symlink()))
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "md"))
            .filter_map(|p| {
                let stem = p.file_stem()?.to_str()?.to_string();
                parse_date(&stem)?;
                Some((p, stem))
            })
            .collect()
    } else if !stays_inside(folder) {
        Vec::new()
    } else if let Some(file) = folder.strip_suffix(".md") {
        let path = dir.join(folder);
        let held = path.is_file() && !path.is_symlink();
        held.then(|| (path, file.to_string())).into_iter().collect()
    } else {
        md_files(&dir.join(folder))
            .into_iter()
            .filter_map(|path| {
                let rel = path.strip_prefix(dir).ok()?.with_extension("");
                let parts: Vec<_> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect();
                Some((path, parts.join("/")))
            })
            .collect()
    };
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

fn stays_inside(folder: &str) -> bool {
    use std::path::Component::{CurDir, Normal};
    Path::new(folder)
        .components()
        .all(|c| matches!(c, Normal(_) | CurDir))
}

/// Every `.md` under `at`, dotfiles skipped, links not followed (they could lead out).
pub(super) fn md_files(at: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.')
            || entry.file_type().is_ok_and(|t| t.is_symlink())
        {
            continue;
        }
        if path.is_dir() {
            out.extend(md_files(&path));
        } else if path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
    out
}

impl Wiki {
    /// Reads every level's files and builds the graph; a missing directory is empty.
    pub fn build(levels: Vec<Level>, ontology: Ontology) -> Result<Wiki> {
        Wiki::build_with_tasks(levels, Vec::new(), ontology)
    }

    /// [`Wiki::build`], plus the tasks of the projects in scope as nodes of their own.
    pub fn build_with_tasks(
        levels: Vec<Level>,
        tasks: Vec<TaskFact>,
        ontology: Ontology,
    ) -> Result<Wiki> {
        // list the files first, then read them side by side (most of the time is I/O)
        let mut jobs: Vec<(usize, &Place, PathBuf, String)> = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        for (li, level) in levels.iter().enumerate() {
            for place in ontology.places.iter().filter(|p| p.kind == level.kind) {
                for (path, rel) in files_of(&level.dir, &place.folder) {
                    if seen.insert(path.clone()) {
                        jobs.push((li, place, path, rel));
                    }
                }
            }
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let chunk = jobs.len().div_ceil(threads).max(64);
        let (levels_ref, ontology_ref) = (&levels, &ontology);
        let nodes: Vec<Node> = std::thread::scope(|scope| {
            let readers: Vec<_> = jobs
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || {
                        (part.iter())
                            .map(|(li, place, path, rel)| {
                                let level = &levels_ref[*li];
                                read_node(ontology_ref, *li, level, place, path, rel)
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            readers
                .into_iter()
                .flat_map(|r| r.join().expect("a reader does not panic"))
                .collect()
        });
        let index = (nodes.iter().enumerate())
            .map(|(i, n)| ((n.level, n.rel.clone()), i))
            .collect();
        let by_iri = (nodes.iter().enumerate())
            .map(|(i, n)| (n.iri.as_str().to_string(), i))
            .collect();
        let mut wiki = Wiki {
            levels,
            tasks,
            nodes,
            dangling: Vec::new(),
            ontology,
            store: Store::new().map_err(failed)?,
            index,
            by_iri,
        };
        wiki.fill()?;
        Ok(wiki)
    }

    /// The node `target` names in a page of `from`: `label:path` for any level, else a path looked up in `from`, then the levels around it, nearest first; `wiki/` may be left out.
    pub fn resolve(&self, from: usize, target: &str) -> Option<usize> {
        let target = target.trim().trim_start_matches('/');
        let target = target.strip_suffix(".md").unwrap_or(target);
        if let Some((label, rel)) = target.split_once(':')
            && let Some(l) = self.levels.iter().position(|l| l.label == label)
        {
            return self.find_in(l, rel);
        }
        let mut at = Some(from);
        while let Some(l) = at {
            if let Some(i) = self.find_in(l, target) {
                return Some(i);
            }
            at = self.levels[l].parent;
        }
        None
    }

    fn find_in(&self, level: usize, rel: &str) -> Option<usize> {
        [rel.to_string(), format!("wiki/{rel}")]
            .into_iter()
            .find_map(|r| self.index.get(&(level, r)).copied())
    }

    /// How a node is written when asked from `from`: its path if that names it from there (nearest level wins), else `label:path`; so an id resolves back to its node.
    pub fn id(&self, node: usize, from: usize) -> String {
        let n = &self.nodes[node];
        if self.resolve(from, &n.rel) == Some(node) {
            n.rel.clone()
        } else {
            format!("{}:{}", self.levels[n.level].label, n.rel)
        }
    }

    /// Relations from `node`, written and derived (inverses: backlinks are `referencedBy`, `includedIn`, `sourceOf`), as `(property, node)`;
    /// a property implied by a more specific one for the same target is left out. Sorted.
    pub fn edges_out(&self, node: usize) -> Vec<(String, usize)> {
        let subject = self.nodes[node].iri.as_ref();
        let mut edges: Vec<(String, usize)> = (self.store)
            .quads_for_pattern(Some(subject.into()), None, None, None)
            .flatten()
            .filter_map(|quad| {
                let Term::NamedNode(object) = &quad.object else {
                    return None;
                };
                let local = quad.predicate.as_str().strip_prefix(NS)?;
                Some((local.to_string(), *self.by_iri.get(object.as_str())?))
            })
            .collect();
        let implied: Vec<(String, usize)> = (self.ontology.rules.sub_property.iter())
            .filter_map(|(sub, sup)| {
                Some((
                    sub.as_str().strip_prefix(NS)?,
                    sup.as_str().strip_prefix(NS)?,
                ))
            })
            .flat_map(|(sub, sup)| {
                let targets = edges.iter().filter(move |(p, _)| p == sub);
                targets
                    .map(move |(_, o)| (sup.to_string(), *o))
                    .collect::<Vec<_>>()
            })
            .collect();
        edges.retain(|e| !implied.contains(e));
        edges.sort();
        edges.dedup();
        edges
    }

    /// Collects every fact, lets the rules derive the rest, and loads the store once: inserts are transactions, so thousands one by one cost seconds.
    fn fill(&mut self) -> Result<()> {
        let mut facts: HashSet<Fact> = (self.ontology.graph.iter())
            .map(|t| {
                let subject = Term::from(t.subject.into_owned());
                (subject, t.predicate.into_owned(), t.object.into_owned())
            })
            .collect();
        let mut add = |s: &NamedNode, p: &NamedNode, o: Term| {
            facts.insert((Term::from(s.clone()), p.clone(), o));
        };
        let lit = |s: &str| Term::from(Literal::new_simple_literal(s));
        let (type_, label, in_) = (rdf::TYPE.into_owned(), rdfs::LABEL.into_owned(), ns("in"));
        for level in &self.levels {
            let iri = level_iri(&level.label);
            add(&iri, &type_, level.kind.class().into());
            add(&iri, &label, lit(&level.title));
            if let Some(p) = level.parent {
                add(&iri, &in_, level_iri(&self.levels[p].label).into());
            }
        }
        let status = ns("status");
        for task in &self.tasks {
            let iri = level_iri(&task.label);
            add(&iri, &type_, LevelKind::Task.class().into());
            add(&iri, &label, lit(&task.title));
            add(
                &iri,
                &in_,
                level_iri(&self.levels[task.project].label).into(),
            );
            add(&iri, &status, lit(&task.status));
        }
        let mut dangling = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let level = level_iri(&self.levels[node.level].label);
            add(&node.iri, &type_, node.class.clone().into());
            add(&node.iri, &label, lit(&node.title));
            add(&node.iri, &in_, level.into());
            let front = node.front.as_ref();
            for (key, value) in front.iter().flat_map(|f| f.scalars()) {
                if let Some(v) = value {
                    add(&node.iri, &ns(key), lit(v));
                }
            }
            for tag in front.iter().flat_map(|f| &f.tags) {
                add(&node.iri, &ns("tag"), lit(tag));
            }
            for (via, prop, target) in node.written(&self.ontology) {
                match self.resolve(node.level, target) {
                    Some(t) => add(&node.iri, &prop, self.nodes[t].iri.clone().into()),
                    None => dangling.push(Dangling {
                        from: i,
                        via: via.to_string(),
                        target: target.clone(),
                    }),
                }
            }
        }
        self.dangling = dangling;
        entail(&mut facts, &self.ontology.rules);
        let quads = facts.into_iter().filter_map(|(s, p, o)| {
            let subject = NamedOrBlankNode::try_from(s).ok()?;
            Some(Quad::new(subject, p, o, GraphName::DefaultGraph))
        });
        self.store.extend(quads).map_err(failed)
    }

    /// Runs a SPARQL query (prefixes `iter:`, `owl:`, `rdf:`, `rdfs:`, `xsd:` declared); `UPDATE` is not possible: the markdown is where things change.
    pub fn query(&self, sparql: &str) -> Result<Answer> {
        let text = format!("{PREFIXES}{sparql}");
        let prepared = SparqlEvaluator::new().parse_query(&text).map_err(failed)?;
        match prepared.on_store(&self.store).execute().map_err(failed)? {
            QueryResults::Solutions(solutions) => {
                let vars: Vec<String> = (solutions.variables().iter())
                    .map(|v| v.as_str().to_string())
                    .collect();
                let rows = solutions
                    .map(|solution| {
                        let solution = solution.map_err(failed)?;
                        Ok(vars
                            .iter()
                            .map(|v| solution.get(v.as_str()).map(term_text))
                            .collect())
                    })
                    .collect::<Result<_>>()?;
                Ok(Answer::Table(Table { vars, rows }))
            }
            QueryResults::Boolean(b) => Ok(Answer::Boolean(b)),
            QueryResults::Graph(triples) => {
                let mut out = String::new();
                for t in triples {
                    writeln!(out, "{} .", t.map_err(failed)?).expect("writing to a String");
                }
                Ok(Answer::Triples(out))
            }
        }
    }

    pub fn ntriples(&self) -> Result<String> {
        let mut out = Vec::new();
        self.store
            .dump_graph_to_writer(GraphNameRef::DefaultGraph, RdfFormat::NTriples, &mut out)
            .map_err(failed)?;
        String::from_utf8(out).map_err(failed)
    }
}

pub(super) fn term_text(t: &Term) -> String {
    match t {
        Term::NamedNode(n) => n.as_str().to_string(),
        Term::BlankNode(b) => format!("_:{}", b.as_str()),
        Term::Literal(l) => l.value().to_string(),
        #[allow(unreachable_patterns)]
        other => other.to_string(),
    }
}

/// Reads one file as a node of `level`; a note (not a page) is listed, never read: it is the user's.
fn read_node(
    ontology: &Ontology,
    li: usize,
    level: &Level,
    place: &Place,
    path: &Path,
    rel: &str,
) -> Node {
    let stem = rel.rsplit('/').next().unwrap_or(rel).to_string();
    let mut node = Node {
        iri: node_iri(&level.label, rel),
        level: li,
        class: place.class.clone(),
        title: stem,
        front: None,
        front_error: None,
        links: Vec::new(),
        modified: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
        rel: rel.to_string(),
        path: path.to_path_buf(),
    };
    if !ontology.pages.contains(&place.class) {
        return node;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        node.front_error = Some("the file cannot be read".into());
        return node;
    };
    let split = frontmatter::split(&content);
    if let Some(yaml) = split.yaml {
        match frontmatter::parse(yaml, &ontology.relation_keys()) {
            Ok(front) => node.front = Some(front),
            Err(e) => node.front_error = Some(e),
        }
    }
    if let Some(title) = frontmatter::title(split.body) {
        node.title = title;
    }
    node.links = frontmatter::wikilinks(split.body);
    node
}

type Fact = (Term, NamedNode, Term);

/// The rules by the term they fire on.
struct Index<'a> {
    sub_class: HashMap<&'a NamedNode, Vec<&'a NamedNode>>,
    sub_property: HashMap<&'a NamedNode, Vec<&'a NamedNode>>,
    inverse: HashMap<&'a NamedNode, Vec<&'a NamedNode>>,
    symmetric: HashSet<&'a NamedNode>,
    transitive: HashSet<&'a NamedNode>,
}

/// `pairs` grouped by their first term (and by their second too, with `both_ways`).
fn by_first(
    pairs: &[(NamedNode, NamedNode)],
    both_ways: bool,
) -> HashMap<&NamedNode, Vec<&NamedNode>> {
    let mut map: HashMap<&NamedNode, Vec<&NamedNode>> = HashMap::new();
    for (a, b) in pairs {
        map.entry(a).or_default().push(b);
        if both_ways {
            map.entry(b).or_default().push(a);
        }
    }
    map
}

/// Adds what the ontology's rules entail: the OWL 2 RL subset of subclass, subproperty, inverse, symmetric and transitive (domains and ranges are constraints for `check`).
/// Each fact is looked at once, when it appears: what it derives is queued, and a transitive property joins it with the facts seen so far.
fn entail(facts: &mut HashSet<Fact>, rules: &Rules) {
    let index = Index {
        sub_class: by_first(&rules.sub_class, false),
        sub_property: by_first(&rules.sub_property, false),
        inverse: by_first(&rules.inverse, true),
        symmetric: rules.symmetric.iter().collect(),
        transitive: rules.transitive.iter().collect(),
    };
    let rdf_type = rdf::TYPE.into_owned();
    type Edges = HashMap<Term, Vec<Term>>;
    let mut edges: HashMap<NamedNode, (Edges, Edges)> = HashMap::new();
    let mut queue: Vec<Fact> = facts.iter().cloned().collect();
    while let Some((s, p, o)) = queue.pop() {
        let mut derived: Vec<Fact> = Vec::new();
        if p == rdf_type
            && let Term::NamedNode(class) = &o
        {
            for sup in index.sub_class.get(class).into_iter().flatten() {
                derived.push((s.clone(), rdf_type.clone(), (*sup).clone().into()));
            }
        }
        for sup in index.sub_property.get(&p).into_iter().flatten() {
            derived.push((s.clone(), (*sup).clone(), o.clone()));
        }
        for other in index.inverse.get(&p).into_iter().flatten() {
            derived.push((o.clone(), (*other).clone(), s.clone()));
        }
        if index.symmetric.contains(&p) {
            derived.push((o.clone(), p.clone(), s.clone()));
        }
        if index.transitive.contains(&p) {
            let (to, from) = edges.entry(p.clone()).or_default();
            for next in to.get(&o).into_iter().flatten() {
                derived.push((s.clone(), p.clone(), next.clone()));
            }
            for before in from.get(&s).into_iter().flatten() {
                derived.push((before.clone(), p.clone(), o.clone()));
            }
            to.entry(s.clone()).or_default().push(o.clone());
            from.entry(o.clone()).or_default().push(s.clone());
        }
        for fact in derived {
            // a literal cannot be a subject: a rule that would make one is skipped
            if !matches!(fact.0, Term::Literal(_)) && facts.insert(fact.clone()) {
                queue.push(fact);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wiki::testutil::*;

    fn ask(w: &Wiki, q: &str) -> bool {
        match w.query(q).expect("query") {
            Answer::Boolean(b) => b,
            other => panic!("not an ASK: {other:?}"),
        }
    }

    const IDEA: &str = "<urn:iter:acme.app/wiki/ideas/retry>";
    const CONCEPT: &str = "<urn:iter:acme.app/wiki/concepts/backoff>";
    const NOTE: &str = "<urn:iter:acme.app/2026-10-27>";
    const PLAN: &str = "<urn:iter:acme.app.task-7/plan>";

    /// `(ASK pattern, is it true)` on the fixture: the class comes from the folder, front matter
    /// and links become triples, and the OWL rules derive the rest.
    #[test]
    fn the_graph_answers_what_the_files_and_the_rules_say() {
        let w = build(&fixture("asks"));
        let cases = [
            (format!("{IDEA} a iter:Idea"), true),
            (format!("{CONCEPT} a iter:Concept"), true),
            (format!("{NOTE} a iter:Note"), true),
            (format!("{PLAN} a iter:Plan"), true),
            (format!("{PLAN} a iter:Page"), true),
            (format!("{NOTE} a iter:Page"), false),
            (
                format!(
                    "{IDEA} iter:description \"Retries need a budget\" ; iter:tag \"net\" ; iter:source {NOTE}"
                ),
                true,
            ),
            (format!("{IDEA} iter:ref {CONCEPT}"), true),
            (format!("{IDEA} rdfs:label \"Retry budget\""), true),
            (format!("{CONCEPT} iter:ref {IDEA}"), true),
            (format!("{IDEA} iter:includedIn {CONCEPT}"), true),
            (format!("{IDEA} iter:referencedBy {CONCEPT}"), true),
            (format!("{IDEA} iter:in <urn:iter:acme>"), true),
            (
                "<urn:iter:acme.app.task-7> iter:in <urn:iter:acme>".into(),
                true,
            ),
        ];
        for (pattern, expected) in cases {
            assert_eq!(
                ask(&w, &format!("ASK {{ {pattern} }}")),
                expected,
                "{pattern}"
            );
        }
    }

    #[test]
    fn notes_are_listed_but_never_read() {
        let w = build(&fixture("notes"));
        let note = w
            .nodes
            .iter()
            .find(|n| n.rel == "2026-10-27")
            .expect("note");
        assert!(note.front.is_none() && note.front_error.is_none() && note.links.is_empty());
    }

    #[test]
    fn a_link_resolves_in_its_level_then_outward_or_by_label() {
        let w = build(&fixture("resolve"));
        let org_page = w
            .nodes
            .iter()
            .position(|n| n.rel == "wiki/entities/ci")
            .expect("ci");
        let target = w.resolve(w.nodes[org_page].level, "acme.app:concepts/backoff");
        assert_eq!(
            target.map(|i| w.nodes[i].rel.as_str()),
            Some("wiki/concepts/backoff")
        );
        let from_task = w.resolve(0, "concepts/backoff").expect("found");
        assert_eq!(w.id(from_task, 0), "wiki/concepts/backoff");
        assert_eq!(w.resolve(0, "ideas/nothing"), None);
    }

    #[test]
    fn unresolved_targets_are_dangling_not_triples() {
        let w = build(&fixture("dangling"));
        let from = w
            .nodes
            .iter()
            .position(|n| n.rel == "wiki/entities/ci")
            .expect("ci");
        assert_eq!(
            w.dangling,
            [Dangling {
                from,
                via: "[[link]]".into(),
                target: "missing".into()
            }]
        );
    }

    #[test]
    fn select_returns_a_table_and_a_bad_query_is_an_error() {
        let w = build(&fixture("select"));
        let Answer::Table(t) = w
            .query("SELECT ?a WHERE { ?p iter:description ?a ; a iter:Concept }")
            .expect("query")
        else {
            panic!("not a table")
        };
        assert_eq!(t.vars, ["a"]);
        assert_eq!(t.rows, [[Some("Back off between retries".to_string())]]);
        assert!(w.query("SELEKT nothing").is_err());
        assert!(w.query("INSERT DATA { <a:a> <a:b> <a:c> }").is_err());
    }

    #[test]
    fn a_page_with_broken_front_matter_is_kept_with_the_error() {
        let root = fixture("broken");
        write(
            &root.join("acme/app"),
            "wiki/ideas/bad.md",
            "---\ndescription: [a, b]\n---\n",
        );
        let w = build(&root);
        let bad = w
            .nodes
            .iter()
            .find(|n| n.rel == "wiki/ideas/bad")
            .expect("bad");
        assert!(bad.front.is_none() && bad.front_error.is_some());
    }

    #[test]
    fn a_missing_directory_is_an_empty_level() {
        let root = scratch("empty");
        let w = build(&root);
        assert!(w.nodes.is_empty());
        assert!(ask(
            &w,
            "ASK { <urn:iter:acme.app> iter:in <urn:iter:acme> }"
        ));
    }

    #[test]
    fn the_graph_exports_as_ntriples() {
        let w = build(&fixture("export"));
        let nt = w.ntriples().expect("dump");
        assert!(
            nt.contains("<urn:iter:ns:description>") && nt.contains("Back off between retries")
        );
    }

    #[test]
    fn an_id_resolves_back_to_its_node_and_is_prefixed_only_when_shadowed() {
        let root = fixture("ids");
        write(
            &root.join("acme/app"),
            "wiki/concepts/same.md",
            "---\ndescription: p\n---\n",
        );
        write(
            &root.join("acme/app"),
            "tasks/7/sketches/same.md",
            "---\ndescription: t\n---\n",
        );
        write(
            &root.join("acme/app/tasks/7"),
            "wiki/concepts/same.md",
            "---\ndescription: t\n---\n",
        );
        let w = build(&root);
        for from in 0..w.levels.len() {
            for node in 0..w.nodes.len() {
                let id = w.id(node, from);
                assert_eq!(w.resolve(from, &id), Some(node), "{id} from {from}");
            }
        }
        let task_page = w
            .nodes
            .iter()
            .position(|n| n.rel == "sketches/same")
            .expect("sketch");
        assert_eq!(w.id(task_page, 0), "sketches/same");
        assert_eq!(w.id(task_page, 1), "acme.app.task-7:sketches/same");
    }

    /// `cargo test --release -- --ignored --nocapture timing`
    #[test]
    #[ignore]
    fn timing_of_a_big_wiki() {
        use std::time::Instant;
        let root = big("timing", 5000);
        let t = Instant::now();
        let w = Wiki::build(
            vec![Level {
                kind: LevelKind::Project,
                label: "acme.app".into(),
                title: "app".into(),
                dir: root.join("acme/app"),
                parent: None,
            }],
            Ontology::load(None).expect("ontology"),
        )
        .expect("builds");
        let built = t.elapsed();
        let t = Instant::now();
        let found = crate::wiki::retrieve::find(&w, 0, "topic 17 t3", 800);
        let find = t.elapsed();
        let t = Instant::now();
        let near = crate::wiki::retrieve::neighbors(&w, 0, 10, 2, &[]);
        let neighbors = t.elapsed();
        let t = Instant::now();
        let issues = crate::wiki::check::check(&w, 0);
        let checked = t.elapsed();
        let t = Instant::now();
        let Answer::Table(rows) = w
            .query("SELECT (COUNT(*) AS ?n) WHERE { ?a iter:ref ?b . ?b iter:ref ?c }")
            .expect("query")
        else {
            panic!("table")
        };
        let sparql = t.elapsed();
        println!(
            "5000 pages: build {built:?} | find {find:?} ({} hits) | neighbors {neighbors:?} ({}) | check {checked:?} ({} issues) | 2-hop sparql {sparql:?} ({:?})",
            found.hits.len(),
            near.len(),
            issues.len(),
            rows.rows[0][0]
        );
    }

    #[test]
    fn an_ontology_folder_stays_inside_its_level() {
        assert!(stays_inside("wiki/ideas"));
        assert!(stays_inside("."));
        assert!(!stays_inside("../other"));
        assert!(!stays_inside("wiki/../../x"));
        assert!(!stays_inside("/etc"));
    }

    /// An IRI path part keeps `-._~` and `/` (a label's folders stay folders) and encodes the rest, `!*'()` included.
    #[test]
    fn an_iri_path_part_keeps_the_slash() {
        assert_eq!(encode("ideas/a b"), "ideas/a%20b");
        assert_eq!(encode("-._~/"), "-._~/");
        assert_eq!(encode("!*'()"), "%21%2A%27%28%29");
        assert_eq!(encode("é#?"), "%C3%A9%23%3F");
        assert_eq!(encode(""), "");
    }
}
