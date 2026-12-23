//! A test added between existing items has no definition in records of the
//! base revision. It changes no existing code, so it is run by name instead
//! of widening the plan to its crate. Anything less certain keeps the line,
//! and with it the ordinary fallback.
use crate::cli::Failure;
use pion::git::ChangedLine;
use pion::plan::AddedTests;
use pion::symbols::TestCase;
use pion::{PackageName, ReferenceGraph, RepoPath, TestName};
use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Item, ItemFn};

/// Removes from `lines` the insertions that only add tests, and returns them.
pub(super) fn extract(
    graph: &ReferenceGraph,
    lines: &mut BTreeMap<RepoPath, Vec<ChangedLine>>,
    versions: impl Fn(&RepoPath) -> Result<Option<(String, String)>, Failure>,
) -> Result<AddedTests, Failure> {
    let mut added = AddedTests::new();
    for (path, changes) in lines {
        if path.as_path().extension() != Some("rs") || !changes.iter().any(insertion) {
            continue;
        }
        let Some(file) = versions(path)?.and_then(|(old, new)| File::parse(&old, &new)) else {
            continue;
        };
        let prefixes = file.prefixes(graph, path);
        if prefixes.is_empty() {
            continue;
        }
        changes.retain(|change| {
            let Some(found) = file.locate(change) else {
                return true;
            };
            for ((modules, name), (package, prefix)) in found
                .iter()
                .flat_map(|test| prefixes.iter().map(move |prefix| (test, prefix)))
            {
                let full = std::iter::once(prefix.as_str())
                    .filter(|p| !p.is_empty())
                    .chain(modules.iter().map(String::as_str))
                    .chain([name.as_str()])
                    .collect::<Vec<_>>()
                    .join("::");
                added
                    .entry(package.clone())
                    .or_default()
                    .insert(TestName::new(full));
            }
            false
        });
    }
    Ok(added)
}

/// A changed source file at both revisions.
struct File {
    old: syn::File,
    new: syn::File,
    tokens: TokenStream,
}

impl File {
    fn parse(before: &str, after: &str) -> Option<Self> {
        Some(Self {
            old: crate::source::syntax(before).ok()?,
            new: crate::source::syntax(after).ok()?,
            tokens: after.parse().ok()?,
        })
    }

    /// What the recorded tests of this file are named before the modules
    /// written in the file itself, with the package of each.
    fn prefixes(&self, graph: &ReferenceGraph, path: &RepoPath) -> BTreeSet<(PackageName, String)> {
        let mut existing = Vec::new();
        functions(&self.old.items, &mut Vec::new(), &mut existing);
        let mut prefixes = BTreeSet::new();
        for (modules, f) in existing {
            let mut tail: Vec<_> = modules.iter().map(String::as_str).collect();
            let name = f.sig.ident.to_string();
            tail.push(&name);
            // Compiler records put the test's marker on the attribute's line
            // and its body below, so look from the first attribute on.
            let first = f.span().start().line as u32 - 1;
            let last = f.sig.ident.span().start().line as u32 - 1;
            for id in (first..=last).flat_map(|line| graph.definitions_at_line(path, line)) {
                prefixes.extend(graph.test(id).and_then(|case| prefix(case, &tail)));
            }
        }
        prefixes
    }

    /// The modules and name of each test `change` adds, when it adds only
    /// tests whose names are written nowhere else in the file.
    fn locate(&self, change: &ChangedLine) -> Option<Vec<(Vec<String>, String)>> {
        let mut current = Vec::new();
        functions(&self.new.items, &mut Vec::new(), &mut current);
        added_tests(change)?
            .into_iter()
            .map(|(name, inserted)| {
                // A second mention could now resolve to the new function.
                let mut matching = current.iter().filter(|(_, f)| f.sig.ident == name);
                let (Some((modules, f)), None) = (matching.next(), matching.next()) else {
                    return None;
                };
                // An attribute of the next item can end up on the new test,
                // which then no longer applies to that item.
                (occurrences(self.tokens.clone(), &name) == 1
                    && f.to_token_stream().to_string() == inserted)
                    .then(|| (modules.clone(), name))
            })
            .collect()
    }
}

fn prefix(case: &TestCase, tail: &[&str]) -> Option<(PackageName, String)> {
    let parts: Vec<&str> = case.name.as_ref()?.as_str().split("::").collect();
    parts.ends_with(tail).then(|| {
        (
            case.package.clone(),
            parts[..parts.len() - tail.len()].join("::"),
        )
    })
}

fn insertion(change: &ChangedLine) -> bool {
    change.gap_to.is_some() && change.addition_only
}

/// The name and tokens of each function an insertion adds, when it adds
/// only tests.
fn added_tests(change: &ChangedLine) -> Option<Vec<(String, String)>> {
    if !insertion(change) {
        return None;
    }
    let file = syn::parse_file(change.text.as_deref()?).ok()?;
    if !file.attrs.is_empty() || file.items.is_empty() {
        return None;
    }
    file.items
        .iter()
        .map(|item| match item {
            Item::Fn(f) if contained_test(f) => {
                Some((f.sig.ident.to_string(), f.to_token_stream().to_string()))
            }
            _ => None,
        })
        .collect()
}

/// A plain test whose body cannot change anything outside itself.
fn contained_test(f: &ItemFn) -> bool {
    let name = |attribute: &syn::Attribute| {
        let path = attribute.path();
        path.segments.last().map(|s| s.ident.to_string())
    };
    let is_test = f.attrs.iter().any(|a| name(a).as_deref() == Some("test"));
    let known = f.attrs.iter().all(|a| {
        matches!(
            name(a).as_deref(),
            Some("test" | "ignore" | "should_panic" | "doc" | "allow" | "expect" | "cfg")
        )
    });
    let mut body = Body::default();
    body.visit_block(&f.block);
    is_test && known && !body.escapes && body.implemented.is_subset(&body.declared)
}

#[derive(Default)]
struct Body {
    declared: BTreeSet<String>,
    implemented: BTreeSet<String>,
    escapes: bool,
}

impl<'ast> Visit<'ast> for Body {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        self.declared.insert(item.ident.to_string());
        syn::visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        self.declared.insert(item.ident.to_string());
        syn::visit::visit_item_enum(self, item);
    }

    // An impl applies everywhere, even when written inside a function.
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        self.implemented
            .insert(item.self_ty.to_token_stream().to_string());
        syn::visit::visit_item_impl(self, item);
    }

    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        const GLOBAL: [&str; 8] = [
            "no_mangle",
            "export_name",
            "link_section",
            "used",
            "macro_export",
            "ctor",
            "distributed_slice",
            "global_allocator",
        ];
        let tokens = attribute.meta.to_token_stream();
        self.escapes |= GLOBAL
            .iter()
            .any(|name| occurrences(tokens.clone(), name) > 0);
    }

    // `inventory::submit!` and its like register code with the whole binary.
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        self.escapes |= item.path.segments.last().is_some_and(|s| {
            let name = s.ident.to_string();
            name == "macro_rules" || name.contains("submit")
        });
    }
}

type Functions<'a> = Vec<(Vec<String>, &'a ItemFn)>;

fn functions<'a>(items: &'a [Item], modules: &mut Vec<String>, result: &mut Functions<'a>) {
    for item in items {
        match item {
            Item::Fn(f) => result.push((modules.clone(), f)),
            Item::Mod(m) => {
                if let Some((_, items)) = &m.content {
                    modules.push(m.ident.to_string());
                    functions(items, modules, result);
                    modules.pop();
                }
            }
            _ => {}
        }
    }
}

fn occurrences(tokens: TokenStream, name: &str) -> usize {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Ident(ident) => usize::from(ident == name),
            TokenTree::Group(group) => occurrences(group.stream(), name),
            _ => 0,
        })
        .sum()
}
