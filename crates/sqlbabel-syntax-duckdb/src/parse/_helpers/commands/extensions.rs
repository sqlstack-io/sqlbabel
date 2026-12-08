//! `LoadStatement`, `InstallStatement`, `UpdateExtensionsStatement` and `CheckpointStatement`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::Install;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{boolean, null, string, utility};

impl Parser<'_> {
    /// `FORCE INSTALL ...` or `FORCE CHECKPOINT ...`; `FORCE` starts no other statement.
    pub(crate) fn force_statement(&mut self) -> Parsing<Expression> {
        match self.kw_at(1, "CHECKPOINT") {
            true => self.checkpoint_statement(),
            false => self.install_statement(),
        }
    }

    /// `InstallStatement`: an `Install` tree, or a gap when it loads too or names a version.
    pub(crate) fn install_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        let force: bool = self.eat_kw("FORCE");
        self.expect_kw("INSTALL")?;
        let and_load: bool = self.eat_kw("AND");
        if and_load {
            self.expect_kw("LOAD")?;
        }
        let this: Expression = self.identifier_or_string()?;
        let from: Option<Expression> = self.extension_source()?;
        let versioned: bool = self.eat_kw("VERSION");
        if versioned {
            self.identifier_or_string()?;
        }
        if and_load || versioned {
            self.gap("install_options", start);
            return Ok(null());
        }
        Ok(Expression::Install(Box::new(Install {
            this: Box::new(this),
            from_: from.map(Box::new),
            force: force.then(|| Box::new(boolean(true))),
            and_load: false,
            version: None,
        })))
    }

    /// `LoadStatement`: `LOAD name [FROM source] [AS alias]`, kept as a gap.
    pub(crate) fn load_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("LOAD")?;
        self.col_id_or_string()?;
        self.extension_source()?;
        if self.eat_kw("AS") {
            self.name(is_identifier)?;
        }
        self.gap("load", start);
        Ok(null())
    }

    /// `UpdateExtensionsStatement`: `UPDATE EXTENSIONS [(name, ...)]`, kept as a gap.
    pub(crate) fn update_extensions_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("UPDATE")?;
        self.expect_kw("EXTENSIONS")?;
        if self.is_char('(') {
            self.parenthesized(|parser| parser.name(is_identifier))?;
        }
        self.gap("update_extensions", start);
        Ok(null())
    }

    /// `CheckpointStatement`: `[FORCE] CHECKPOINT [catalog]`, by the keywords written and the catalog named.
    pub(crate) fn checkpoint_statement(&mut self) -> Parsing<Expression> {
        let force: bool = self.eat_kw("FORCE");
        self.expect_kw("CHECKPOINT")?;
        let operands: Vec<Expression> = match self.is(is_identifier) {
            true => vec![Expression::Identifier(self.name(is_identifier)?)],
            false => Vec::new(),
        };
        let kind: &str = match force {
            true => "FORCE CHECKPOINT",
            false => "CHECKPOINT",
        };
        Ok(utility(kind, Vec::new(), operands))
    }

    /// `FromSource`: `FROM` a repository name or a repository URL as a string.
    fn extension_source(&mut self) -> Parsing<Option<Expression>> {
        match self.eat_kw("FROM") {
            true => self.identifier_or_string().map(Some),
            false => Ok(None),
        }
    }

    /// `IdentifierOrStringLiteral`: a name as an identifier, or a string as a string literal.
    fn identifier_or_string(&mut self) -> Parsing<Expression> {
        match self.string_at(0) {
            true => Ok(string(&self.string_lit()?)),
            false => Ok(Expression::Identifier(self.name(is_identifier)?)),
        }
    }
}
