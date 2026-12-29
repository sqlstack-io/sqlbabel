//! Literal substring matching and ordered byte similarity on bounded ASCII columns.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{TEXT_MATCH, TEXT_SIMILARITY};
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{TEXT_MATCH_ID, TEXT_SIMILARITY_ID};
use crate::steps::models::{ElementKind, ScalarOperand, TextColumn, TypedStep};

impl ScalarOperand {
    fn ascii_column(self, input: &TextColumn<'_>) -> bool {
        self.kind == ElementKind::String && input.rows > 0 && input.rows == input.values.len()
            && input.values.iter().all(|v| match v {
                Some(s) => s.len() <= 64 && s.is_ascii() && !s.contains('\0'),
                None => self.nullable,
            })
    }

    /// A literal-only pattern list cannot change meaning under regex compilation.
    pub fn text_match(self, input: TextColumn<'_>, patterns: &[String], log: &ProvenanceLog) -> Option<String> {
        if !self.ascii_column(&input) || !(1..=16).contains(&patterns.len()) || patterns.iter().any(|s| {
            !(1..=64).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_alphanumeric())
        }) {return None;}
        let step = TypedStep { id: TEXT_MATCH_ID, block: TEXT_MATCH };
        let result = if self.nullable {"Nullable(UInt8)"} else {"UInt8"};
        let key = format!("multiMatchAny({},ascii64,{patterns:?})->{result}",self.family());
        let (site,args) = step.open(vec![key], &[input.sql], log);
        let terms = patterns.iter().map(|s| format!("contains({},'{s}')",args[0])).collect::<Vec<_>>().join(" OR ");
        Some(closed(site,&format!("CAST(({terms}) AS UTINYINT)"),log))
    }

    /// A unique literal byte has at most one candidate in its window. Ordered candidates
    /// are precisely the greedy matches, with no transpositions or shared positions.
    pub fn text_similarity(self, name: &str, input: TextColumn<'_>, literal: &str, log: &ProvenanceLog) -> Option<String> {
        let winkler = match name {"jaroSimilarity"=>false,"jaroWinklerSimilarity"=>true,_=>return None};
        let n = literal.len();
        if !self.ascii_column(&input) || n > 16 || !literal.bytes().enumerate().all(|(i,b)| b.is_ascii_alphanumeric() && !literal.as_bytes()[..i].contains(&b)) {return None;}
        for s in input.values.iter().flatten() {
            let radius = (s.len().max(n)/2).saturating_sub(1);
            let mut previous = None;
            for (j,b) in literal.bytes().enumerate() {
                let mut hits = s.bytes().enumerate().filter(|(i,c)| *c==b && i.abs_diff(j)<=radius);
                if let Some((i,_)) = hits.next() {
                    if hits.next().is_some() || previous.is_some_and(|p| p>=i) {return None;}
                    previous = Some(i);
                }
            }
        }
        let step = TypedStep { id: TEXT_SIMILARITY_ID, block: TEXT_SIMILARITY };
        let result = if self.nullable {"Nullable(Float64)"} else {"Float64"};
        let key = format!("{name}({},ascii64,ordered,'{literal}')->{result}",self.family());
        let (site,args) = step.open(vec![key], &[input.sql], log);
        let x = &args[0];
        if n==0 {return Some(closed(site,&format!("length({x})::DOUBLE"),log));}
        let radius = format!("greatest(0,greatest(length({x}),{n}) // 2 - 1)");
        let count = format!("len(list_filter(range(1,{}),lambda j: contains(substr({x},greatest(1,j-({radius})),j+({radius})-greatest(1,j-({radius}))+1),substr('{literal}',j,1))))",n+1);
        // ClickHouse multiplies by a rounded reciprocal. Dividing by three loses a bit.
        let score = format!("CASE WHEN length({x})=0 THEN {n}::DOUBLE WHEN ({count})=0 THEN 0::DOUBLE ELSE (1.0::DOUBLE/3)*(({count})/length({x})+({count})/{n}+1.0::DOUBLE) END");
        let sql = if winkler {
            let prefix = (1..=n.min(4)).rev().map(|i|format!("WHEN starts_with({x},'{}') THEN {i}",&literal[..i])).collect::<Vec<_>>().join(" ");
            format!("list_transform([({score})], lambda score_value: CASE WHEN score_value>0.7::DOUBLE THEN score_value+(CASE {prefix} ELSE 0 END)*0.1::DOUBLE*(1-score_value) ELSE score_value END)[1]")
        } else {score};
        Some(closed(site,&format!("CASE WHEN {x} IS NULL THEN NULL ELSE ({sql}) END"),log))
    }
}
