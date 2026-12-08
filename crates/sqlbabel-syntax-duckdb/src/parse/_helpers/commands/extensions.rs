//! `LoadStatement`, `InstallStatement`, `UpdateExtensionsStatement` and `CheckpointStatement`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::statements::models::{
    ConnectDatabase, Install, LoadExtension, UpdateExtensions,
};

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

    /// `InstallStatement`: an `Install` tree.
    pub(crate) fn install_statement(&mut self) -> Parsing<Expression> {
        let force: bool = self.eat_kw("FORCE");
        self.expect_kw("INSTALL")?;
        let and_load: bool = self.eat_kw("AND");
        if and_load {
            self.expect_kw("LOAD")?;
        }
        let this: Expression = self.identifier_or_string()?;
        let from: Option<Expression> = self.extension_source()?;
        let version: Option<Expression> = match self.eat_kw("VERSION") {
            true => Some(self.identifier_or_string()?),
            false => None,
        };
        Ok(Expression::Install(Box::new(Install {
            this: Box::new(this),
            from_: from.map(Box::new),
            force: force.then(|| Box::new(boolean(true))),
            and_load,
            version: version.map(Box::new),
        })))
    }

    /// `LoadStatement`: `LOAD name [FROM source] [AS alias]`; the tree has no place for an alias,
    /// so one is a gap.
    pub(crate) fn load_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("LOAD")?;
        let this: Expression = self.identifier_or_string()?;
        let from: Option<Expression> = self.extension_source()?;
        if self.eat_kw("AS") {
            self.name(is_identifier)?;
            self.gap("load_alias", start);
            return Ok(null());
        }
        Ok(Expression::LoadExtension(Box::new(LoadExtension {
            this: Box::new(this),
            from_: from.map(Box::new),
        })))
    }

    /// `UpdateExtensionsStatement`: `UPDATE EXTENSIONS [(name, ...)]`.
    pub(crate) fn update_extensions_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("UPDATE")?;
        self.expect_kw("EXTENSIONS")?;
        let names: Vec<Identifier> = match self.is_char('(') {
            true => self.parenthesized(|parser| parser.name(is_identifier))?,
            false => Vec::new(),
        };
        Ok(Expression::UpdateExtensions(Box::new(UpdateExtensions {
            names,
        })))
    }

    /// `CONNECT target` or `DISCONNECT`; anything written after them is left to `opaque_statement`.
    pub(crate) fn connect_statement(&mut self) -> Parsing<Expression> {
        let first: usize = self.at;
        let target: Option<Expression> = match self.eat_kw("DISCONNECT") {
            true => None,
            false => {
                self.expect_kw("CONNECT")?;
                Some(self.identifier_or_string()?)
            }
        };
        if !self.terminal_at(0) {
            self.at = first;
            return self.opaque_statement();
        }
        Ok(Expression::ConnectDatabase(Box::new(ConnectDatabase {
            target: target.map(Box::new),
        })))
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
    pub(crate) fn identifier_or_string(&mut self) -> Parsing<Expression> {
        match self.string_at(0) {
            true => Ok(string(&self.string_lit()?)),
            false => Ok(Expression::Identifier(self.name(is_identifier)?)),
        }
    }
}
