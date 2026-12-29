
use crate::index::SearchIndex;
use crate::model::DocId;
use crate::query::parser::ParsedQuery;
use crate::query::posting_list_merger::{difference, doc_ids_of, intersect, union};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryNode {
    Term(String),
    Phrase {
        terms: Vec<String>,
        original: Option<String>,
    },
    And(Vec<QueryNode>),
    Or(Vec<QueryNode>),
    Not(Box<QueryNode>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EvalError {
    #[error("NOT cannot be evaluated on its own")]
    StandaloneNot,
    #[error("AND of only NOT nodes")]
    OnlyNegations,
}

/// `None` when there is nothing positive to search for.
pub fn build_ast(parsed: &ParsedQuery) -> Option<QueryNode> {
    let terms = parsed.must_terms.iter().cloned().map(QueryNode::Term);
    let phrases = parsed.phrases.iter().enumerate().map(|(i, terms)| QueryNode::Phrase {
        terms: terms.clone(),
        original: parsed.original_phrases.get(i).cloned(),
    });
    let groups = parsed
        .or_groups
        .iter()
        .map(|group| QueryNode::Or(group.iter().cloned().map(QueryNode::Term).collect()));
    let mut children: Vec<QueryNode> = terms.chain(phrases).chain(groups).collect();
    if children.is_empty() {
        return None;
    }
    children.extend(
        parsed
            .excluded_terms
            .iter()
            .map(|t| QueryNode::Not(Box::new(QueryNode::Term(t.clone())))),
    );
    Some(QueryNode::And(children))
}

impl QueryNode {
    /// Doc ids in ascending order.
    pub fn evaluate(&self, index: &dyn SearchIndex) -> Result<Vec<DocId>, EvalError> {
        match self {
            Self::Term(term) => Ok(doc_ids_of(&index.get_postings(term))),
            Self::Phrase { terms, original } => {
                if terms.is_empty() {
                    return Ok(Vec::new());
                }
                let all = Self::And(terms.iter().cloned().map(Self::Term).collect());
                let mut docs = all.evaluate(index)?;
                docs.retain(|&id| index.matches_phrase(terms, original.as_deref(), id));
                Ok(docs)
            }
            Self::And(children) => evaluate_and(children, index),
            Self::Or(children) => children
                .iter()
                .try_fold(Vec::new(), |acc, child| Ok(union(&acc, &child.evaluate(index)?))),
            Self::Not(_) => Err(EvalError::StandaloneNot),
        }
    }

    pub fn estimated_size(&self, index: &dyn SearchIndex) -> usize {
        match self {
            Self::Term(term) => index.document_frequency(term),
            Self::Phrase { terms, .. } => terms.iter().map(|t| index.document_frequency(t)).min().unwrap_or(0),
            Self::And(children) => children
                .iter()
                .filter(|c| !matches!(c, Self::Not(_)))
                .map(|c| c.estimated_size(index))
                .min()
                .unwrap_or(0),
            Self::Or(children) => children
                .iter()
                .map(|c| c.estimated_size(index))
                .fold(0usize, usize::saturating_add)
                .min(i32::MAX as usize),
            Self::Not(_) => index.total_docs(),
        }
    }

    pub fn describe(&self) -> String {
        let join =
            |children: &[Self], op| format!("({})", children.iter().map(Self::describe).collect::<Vec<_>>().join(op));
        match self {
            Self::Term(term) => term.clone(),
            Self::Phrase { terms, .. } => format!("\"{}\"", terms.join(" ")),
            Self::And(children) => join(children, " AND "),
            Self::Or(children) => join(children, " OR "),
            Self::Not(inner) => format!("NOT {}", inner.describe()),
        }
    }
}

/// Positives shortest-first, then the negations are subtracted.
fn evaluate_and(children: &[QueryNode], index: &dyn SearchIndex) -> Result<Vec<DocId>, EvalError> {
    if children.is_empty() {
        return Ok(Vec::new());
    }
    let mut positives = Vec::with_capacity(children.len());
    let mut negatives = Vec::new();
    for child in children {
        match child {
            QueryNode::Not(inner) => negatives.push(inner),
            other => positives.push(other),
        }
    }
    positives.sort_by_cached_key(|node| node.estimated_size(index));
    let Some((first, rest)) = positives.split_first() else {
        return Err(EvalError::OnlyNegations);
    };
    let mut docs = first.evaluate(index)?;
    for node in rest {
        if docs.is_empty() {
            return Ok(docs);
        }
        docs = intersect(&docs, &node.evaluate(index)?);
    }
    for inner in negatives {
        if docs.is_empty() {
            break;
        }
        docs = difference(&docs, &inner.evaluate(index)?);
    }
    Ok(docs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::posting_list_merger::tests::MockIndex;

    fn term(t: &str) -> QueryNode {
        QueryNode::Term(t.into())
    }

    fn not(t: &str) -> QueryNode {
        QueryNode::Not(Box::new(term(t)))
    }

    fn phrase(terms: &[&str]) -> QueryNode {
        QueryNode::Phrase {
            terms: terms.iter().map(|t| t.to_string()).collect(),
            original: None,
        }
    }

    fn index() -> MockIndex {
        MockIndex::new(&["máy xách", "laptop giá rẻ", "máy giá rẻ", "điện"])
    }

    #[test]
    fn boolean_evaluation() {
        use QueryNode::{And, Or};
        let index = index();
        let eval = |node: QueryNode| node.evaluate(&index).unwrap();
        assert_eq!(eval(term("máy")), [0, 2]);
        assert_eq!(term("máy").estimated_size(&index), 2);
        assert_eq!(term("none").estimated_size(&index), 0);
        assert_eq!(eval(And(vec![term("máy"), term("giá")])), [2]);
        assert!(eval(And(vec![term("none"), term("máy")])).is_empty());
        assert!(eval(And(vec![])).is_empty());
        let either = Or(vec![term("máy"), term("laptop")]);
        assert_eq!(eval(either.clone()), [0, 1, 2]);
        assert_eq!(either.estimated_size(&index), 3);
        let both = And(vec![either, term("giá")]);
        assert_eq!(both.describe(), "((máy OR laptop) AND giá)");
        assert_eq!(eval(both), [1, 2]);
        assert_eq!(eval(And(vec![term("giá"), not("laptop")])), [2]);
        assert_eq!(eval(phrase(&["máy", "xách"])), [0]);
        assert!(eval(phrase(&["xách", "máy"])).is_empty());
        assert!(eval(phrase(&["máy", "rẻ"])).is_empty());
        assert!(eval(phrase(&[])).is_empty());
        assert_eq!(phrase(&["máy", "xách"]).describe(), "\"máy xách\"");
        assert_eq!(not("a").describe(), "NOT a");
        assert_eq!(not("a").estimated_size(&index), 4);
    }

    #[test]
    fn negation_needs_a_positive() {
        let index = index();
        let err = not("laptop").evaluate(&index).unwrap_err();
        assert!(err.to_string().contains("NOT"));
        assert_eq!(
            QueryNode::And(vec![not("laptop")]).evaluate(&index),
            Err(EvalError::OnlyNegations)
        );
    }

    #[test]
    fn build_order_and_empty() {
        let parsed = ParsedQuery {
            must_terms: vec!["a".into()],
            phrases: vec![vec!["b".into()]],
            original_phrases: vec!["b".into()],
            or_groups: vec![vec!["c".into(), "d".into()]],
            excluded_terms: vec!["e".into()],
            ..Default::default()
        };
        assert_eq!(
            build_ast(&parsed).unwrap().describe(),
            "(a AND \"b\" AND (c OR d) AND NOT e)"
        );
        let negative = ParsedQuery {
            excluded_terms: vec!["e".into()],
            ..Default::default()
        };
        assert_eq!(build_ast(&negative), None);
    }
}
