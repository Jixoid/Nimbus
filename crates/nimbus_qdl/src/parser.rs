// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Copyright Kadir Aydın


use std::fmt;
use std::iter::Peekable;
use std::str::Chars;

use crate::ast::{QdlDocument, QdlNode, QdlProps, QdlValue};

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
	Styles,
	Root,
	Node,
	BraceOpen,
	BraceClose,
	BracketOpen,
	BracketClose,
	ParenOpen,
	ParenClose,
	Colon,
	Comma,
	At,
	Caret,
	StringLit(String),
	Number(f64),
	Ident(String),
	Eof,
}

impl Token {
	/// Reserved words are names too where no node can start.
	fn into_name(self) -> Result<String, Self> {
		match self {
			Token::Ident(s) | Token::StringLit(s) => Ok(s),
			Token::Styles => Ok("styles".into()),
			Token::Root => Ok("root".into()),
			Token::Node => Ok("node".into()),
			other => Err(other),
		}
	}
}

impl fmt::Display for Token {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Token::Styles => f.write_str("'styles'"),
			Token::Root => f.write_str("'root'"),
			Token::Node => f.write_str("'node'"),
			Token::BraceOpen => f.write_str("'{'"),
			Token::BraceClose => f.write_str("'}'"),
			Token::BracketOpen => f.write_str("'['"),
			Token::BracketClose => f.write_str("']'"),
			Token::ParenOpen => f.write_str("'('"),
			Token::ParenClose => f.write_str("')'"),
			Token::Colon => f.write_str("':'"),
			Token::Comma => f.write_str("','"),
			Token::At => f.write_str("'@'"),
			Token::Caret => f.write_str("'^'"),
			Token::StringLit(s) => write!(f, "{s:?}"),
			Token::Number(n) => write!(f, "{n}"),
			Token::Ident(s) => write!(f, "'{s}'"),
			Token::Eof => f.write_str("the end of the file"),
		}
	}
}

/// A place in the source, counted from 1.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Position {
	pub line: u32,
	pub column: u32,
}

impl Position {
	fn error(self, what: impl fmt::Display) -> String {
		format!("line {}, column {}: {what}", self.line, self.column)
	}
}

/// The characters of the source, with the place of the next one.
#[derive(Clone)]
struct Source<'a> {
	chars: Peekable<Chars<'a>>,
	at: Position,
}

impl Source<'_> {
	fn peek(&mut self) -> Option<&char> {
		self.chars.peek()
	}

	fn next(&mut self) -> Option<char> {
		let ch = self.chars.next()?;
		if ch == '\n' {
			self.at = Position { line: self.at.line + 1, column: 1 };
		} else {
			self.at.column += 1;
		}
		Some(ch)
	}
}

pub struct Lexer<'a> {
	chars: Source<'a>,
}

impl<'a> Lexer<'a> {
	pub fn new(input: &'a str) -> Self {
		Self {
			chars: Source { chars: input.chars().peekable(), at: Position { line: 1, column: 1 } },
		}
	}

	pub fn tokenize(mut self) -> Result<Vec<(Token, Position)>, String> {
		let mut tokens = Vec::new();

		while let Some(&ch) = self.chars.peek() {
			let at = self.chars.at;
			if ch.is_whitespace() {
				self.chars.next();
				continue;
			}

			// Single line comment
			if ch == '/' {
				self.chars.next();
				if let Some(&next_ch) = self.chars.peek() {
					if next_ch == '/' {
						self.chars.next();
						while let Some(&c) = self.chars.peek() {
							self.chars.next();
							if c == '\n' {
								break;
							}
						}
						continue;
					} else if next_ch == '*' {
						self.chars.next();
						loop {
							match self.chars.next() {
								Some('*') if self.chars.peek() == Some(&'/') => {
									self.chars.next();
									break;
								}
								Some(_) => {}
								None => return Err(at.error("This comment has no end")),
							}
						}
						continue;
					}
				}
				return Err(at.error("Unexpected character '/'"));
			}

			match ch {
				'{' => {
					self.chars.next();
					tokens.push((Token::BraceOpen, at));
				}
				'}' => {
					self.chars.next();
					tokens.push((Token::BraceClose, at));
				}
				'[' => {
					self.chars.next();
					tokens.push((Token::BracketOpen, at));
				}
				']' => {
					self.chars.next();
					tokens.push((Token::BracketClose, at));
				}
				':' => {
					self.chars.next();
					tokens.push((Token::Colon, at));
				}
				'(' => {
					self.chars.next();
					tokens.push((Token::ParenOpen, at));
				}
				')' => {
					self.chars.next();
					tokens.push((Token::ParenClose, at));
				}
				',' => {
					self.chars.next();
					tokens.push((Token::Comma, at));
				}
				'@' => {
					self.chars.next();
					tokens.push((Token::At, at));
				}
				'^' => {
					self.chars.next();
					tokens.push((Token::Caret, at));
				}
				'"' => {
					self.chars.next();
					let mut s = String::new();
					loop {
						let Some(c) = self.chars.next() else {
							return Err(at.error("This text has no closing quote"));
						};
						if c == '"' {
							break;
						} else if c == '\\' {
							if let Some(esc) = self.chars.next() {
								match esc {
									'n' => s.push('\n'),
									'r' => s.push('\r'),
									't' => s.push('\t'),
									'"' => s.push('"'),
									'\\' => s.push('\\'),
									other => s.push(other),
								}
							}
						} else {
							s.push(c);
						}
					}
					tokens.push((Token::StringLit(s), at));
				}
				_ if ch.is_ascii_digit() || (ch == '-' && self.peek_is_digit()) => {
					let mut s = String::new();
					s.push(self.chars.next().unwrap());
					while let Some(&c) = self.chars.peek() {
						if c.is_ascii_digit() || c == '.' {
							s.push(self.chars.next().unwrap());
						} else {
							break;
						}
					}
					let val: f64 = s.parse().map_err(|e| at.error(format_args!("Invalid number '{s}': {e}")))?;
					tokens.push((Token::Number(val), at));
				}
				_ if ch.is_alphabetic() || ch == '_' => {
					let mut s = String::new();
					while let Some(&c) = self.chars.peek() {
						if c.is_alphanumeric() || c == '_' {
							s.push(self.chars.next().unwrap());
						} else if c == ':' {
							let mut clone = self.chars.clone();
							clone.next();
							if clone.peek() == Some(&':') {
								s.push(self.chars.next().unwrap());
								s.push(self.chars.next().unwrap());
							} else {
								break;
							}
						} else {
							break;
						}
					}

					let tok = match s.as_str() {
						"styles" => Token::Styles,
						"root" => Token::Root,
						"node" => Token::Node,
						_ => Token::Ident(s),
					};
					tokens.push((tok, at));
				}
				other => {
					return Err(at.error(format_args!("Unexpected character '{other}'")));
				}
			}
		}

		tokens.push((Token::Eof, self.chars.at));
		Ok(tokens)
	}

	fn peek_is_digit(&mut self) -> bool {
		let mut clone = self.chars.clone();
		clone.next(); // skip '-'
		clone.peek().map(|c| c.is_ascii_digit()).unwrap_or(false)
	}
}

pub struct Parser {
	tokens: Vec<(Token, Position)>,
	pos: usize,
}

impl Parser {
	pub fn new(tokens: Vec<(Token, Position)>) -> Self {
		Self { tokens, pos: 0 }
	}

	fn peek(&self) -> &Token {
		self.tokens.get(self.pos).map_or(&Token::Eof, |(token, _)| token)
	}

	/// Where the next token is, or the last one if there is none.
	fn at(&self) -> Position {
		let token = self.tokens.get(self.pos).or(self.tokens.last());
		token.map_or(Position { line: 1, column: 1 }, |&(_, at)| at)
	}

	fn next(&mut self) -> Token {
		let tok = self.peek().clone();
		if self.pos < self.tokens.len() {
			self.pos += 1;
		}
		tok
	}

	fn expect(&mut self, expected: Token) -> Result<(), String> {
		let at = self.at();
		let tok = self.next();
		if tok == expected {
			Ok(())
		} else {
			Err(at.error(format_args!("Expected {expected}, found {tok}")))
		}
	}

	fn expect_name(&mut self, what: &str) -> Result<String, String> {
		let at = self.at();
		self
			.next()
			.into_name()
			.map_err(|other| at.error(format_args!("Expected {what}, found {other}")))
	}

	pub fn parse_document(&mut self) -> Result<QdlDocument, String> {
		let mut doc = QdlDocument::default();

		loop {
			let at = self.at();
			match self.next() {
				Token::Eof => return Ok(doc),
				Token::Styles => {
					self.expect(Token::BraceOpen)?;
					while !matches!(self.peek(), Token::BraceClose | Token::Eof) {
						let style_name = self.expect_name("the name of a style")?;
						self.expect(Token::BraceOpen)?;
						let props = self.parse_properties_until_brace()?;
						doc.styles.insert(style_name, props);
					}
					self.expect(Token::BraceClose)?;
				}
				Token::Root if doc.root.is_some() => return Err(at.error("There can be only one root")),
				Token::Root => doc.root = Some(self.parse_node_body()?),
				other => return Err(at.error(format_args!("Expected 'styles' or 'root', found {other}"))),
			}
		}
	}

	fn parse_node_body(&mut self) -> Result<QdlNode, String> {
		let at = self.at();
		let kind = match self.next() {
			Token::Ident(s) => s,
			other => return Err(at.error(format_args!("Expected the kind of a node, found {other}"))),
		};

		let name = match self.peek() {
			Token::StringLit(s) => Some(s.clone()),
			_ => None,
		};
		if name.is_some() {
			self.next();
		}

		self.expect(Token::BraceOpen)?;

		let mut styles = Vec::new();
		let mut props = QdlProps::default();
		let mut children = Vec::new();

		while !matches!(self.peek(), Token::BraceClose | Token::Eof) {
			if *self.peek() == Token::Node {
				self.next();
				children.push(self.parse_node_body()?);
				continue;
			}

			let (key, val) = self.parse_property()?;
			match key.as_str() {
				"style" => styles.extend(val.as_str().map(str::to_string)),
				"styles" => styles.extend(val.as_array().unwrap_or_default().iter().filter_map(|v| v.as_str()).map(str::to_string)),
				_ => props.insert(key, val),
			}
		}

		self.expect(Token::BraceClose)?;

		Ok(QdlNode {
			kind,
			name,
			styles,
			props,
			children,
		})
	}

	/// `key: value`, or `key { ... }` for an object, and the comma that may follow.
	fn parse_property(&mut self) -> Result<(String, QdlValue), String> {
		let key = self.expect_name("a property")?;
		let at = self.at();
		let val = match self.next() {
			Token::Colon => self.parse_value()?,
			Token::BraceOpen => QdlValue::Object(self.parse_properties_until_brace()?.into_iter().collect()),
			other => return Err(at.error(format_args!("Expected ':' after '{key}', found {other}"))),
		};
		if *self.peek() == Token::Comma {
			self.next();
		}
		Ok((key, val))
	}

	fn parse_properties_until_brace(&mut self) -> Result<QdlProps, String> {
		let mut props = QdlProps::default();
		while !matches!(self.peek(), Token::BraceClose | Token::Eof) {
			let (key, val) = self.parse_property()?;
			props.insert(key, val);
		}
		self.expect(Token::BraceClose)?;
		Ok(props)
	}

	fn parse_value(&mut self) -> Result<QdlValue, String> {
		let at = self.at();
		match self.next() {
			Token::StringLit(s) => Ok(QdlValue::String(s)),
			Token::Number(n) => Ok(QdlValue::Number(n)),
			Token::Ident(s) => match s.as_str() {
				"true" => Ok(QdlValue::Bool(true)),
				"false" => Ok(QdlValue::Bool(false)),
				"tr" if *self.peek() == Token::ParenOpen => {
					self.next();
					let at = self.at();
					let Token::StringLit(key) = self.next() else {
						return Err(at.error("Expected the key of a text in quotes, as in tr(\"save\")"));
					};
					self.expect(Token::ParenClose)?;
					Ok(QdlValue::Translated(key))
				}
				_ => Ok(QdlValue::Ident(s)),
			},
			Token::BracketOpen => {
				let mut arr = Vec::new();
				while !matches!(self.peek(), Token::BracketClose | Token::Eof) {
					arr.push(self.parse_value()?);
					if *self.peek() == Token::Comma {
						self.next();
					}
				}
				self.expect(Token::BracketClose)?;
				Ok(QdlValue::Array(arr))
			}
			Token::BraceOpen => Ok(QdlValue::Object(self.parse_properties_until_brace()?.into_iter().collect())),
			Token::At => {
				let mut anchor_str = "@".to_string();
				if *self.peek() == Token::Caret {
					self.next();
					anchor_str.push('^');
				} else if let Token::StringLit(s) = self.peek() {
					anchor_str.push_str(s);
					self.next();
				}
				if let Token::StringLit(dir) = self.peek() {
					anchor_str.push(' ');
					anchor_str.push_str(dir);
					self.next();
				}
				Ok(QdlValue::Ident(anchor_str))
			}
			other => Err(at.error(format_args!("Expected a value, found {other}"))),
		}
	}
}

pub fn parse(input: &str) -> Result<QdlDocument, String> {
	let lexer = Lexer::new(input);
	let tokens = lexer.tokenize()?;
	let mut parser = Parser::new(tokens);
	parser.parse_document()
}


#[cfg(test)]
mod tests {
	use super::*;

	fn root(source: &str) -> QdlNode {
		parse(source).unwrap().root.unwrap()
	}

	#[test]
	fn properties_keep_the_order_of_the_source() {
		let node = root("root a::b { z: 1 a: 2, m: 3 z: 4 }");
		let props: Vec<_> = node.props.iter().map(|(key, value)| (key, value.as_f32().unwrap())).collect();
		assert_eq!(props, [("z", 4.0), ("a", 2.0), ("m", 3.0)]);
	}

	#[test]
	fn a_node_takes_several_styles() {
		assert_eq!(root(r#"root a::b { styles: ["x", "y"] style: "z" }"#).styles, ["x", "y", "z"]);
	}

	#[test]
	fn texts_to_translate_have_a_key() {
		let node = root(r#"root a { text: tr("save") items: [tr("one"), "two"] other: tr }"#);
		assert_eq!(node.props.get("text"), Some(&QdlValue::Translated("save".into())));
		let items = [QdlValue::Translated("one".into()), QdlValue::String("two".into())];
		assert_eq!(node.props.get("items").and_then(|v| v.as_array()), Some(&items[..]));
		assert_eq!(node.props.get("other"), Some(&QdlValue::Ident("tr".into())));
		assert!(parse("root a { text: tr(save) }").unwrap_err().starts_with("line 1, column 19: "));
	}

	#[test]
	fn errors_tell_the_place() {
		let error = |source: &str| parse(source).unwrap_err();
		assert_eq!(error("root a::b {\n\ttext \"abc\"\n}"), "line 2, column 7: Expected ':' after 'text', found \"abc\"");
		assert_eq!(error("root a::b {\n  x: }"), "line 2, column 6: Expected a value, found '}'");
		assert_eq!(error("root a::b { x: 1"), "line 1, column 17: Expected '}', found the end of the file");
		assert_eq!(error("root a::b { x: \"1 }"), "line 1, column 16: This text has no closing quote");
		assert_eq!(error("root a::b { }\n/* x"), "line 2, column 1: This comment has no end");
		assert_eq!(error("root a::b { } root a::b { }"), "line 1, column 15: There can be only one root");
	}
}
