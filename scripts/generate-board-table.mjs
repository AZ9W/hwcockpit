// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Writes `crates/hwcockpit-hw/src/motherboard/boards.rs` from the board table
// of LibreHardwareMonitor (ADR-0159, point 5).
//
//   node scripts/generate-board-table.mjs <LibreHardwareMonitor checkout> <commit>
//
// The template keeps, per Super I/O chip family, maker and board model, what
// each input of the chip is on that board: the voltages' names and the
// dividers in front of them, which inputs are not connected, and the names
// of temperatures, fans and fan outputs
// (`LibreHardwareMonitorLib/Hardware/Motherboard/SuperIOHardware.cs`,
// `GetBoardSpecificConfiguration` and the functions it calls). It recognises
// the board by the firmware's baseboard strings
// (`Identification.cs`, `GetManufacturer` and `GetModel`).
//
// That table is code, not data. This script reads the part of C# it is
// written in - switch, case with `when`, if and else, for over a count or an
// array, string arrays, the four kinds of `Add` - and runs it for every chip,
// maker and model the code names, plus one maker and one model it does not
// name. What comes out is one configuration per combination; the script
// keeps those that differ from the one a less specific key gives, and
// writes them as Rust data.
//
// A loop that runs to a count of the chip (`superIO.Fans.Length`) is run to
// the largest index HardwareCockpit reads, and every entry it makes carries the
// count it depends on, so that the service keeps it only where the chip has
// that many.
//
// Anything else in the code - a statement this reader does not know, an
// expression it cannot evaluate - ends the run with the line it stands on,
// unless the statement is one of the few listed in `SKIPPED` with the reason
// it is left out. Nothing is guessed.

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const [checkout, commit] = process.argv.slice(2);
if (checkout === undefined || commit === undefined || !/^[0-9a-f]{40}$/.test(commit)) {
  console.error(
    "usage: node scripts/generate-board-table.mjs <LibreHardwareMonitor checkout> <commit, 40 hex digits>",
  );
  process.exit(2);
}

const MOTHERBOARD = join(checkout, "LibreHardwareMonitorLib", "Hardware", "Motherboard");
const read = (...parts) => readFileSync(join(MOTHERBOARD, ...parts), "utf8").replace(/\r\n/g, "\n");

/** The highest index a loop over a count of the chip is run to, exclusive. */
const LOOP_LIMIT = 32;

/**
 * Statements that are read past rather than run, each with why. Matched
 * against the statement's source text.
 */
const SKIPPED = [
  {
    // ASRock boards whose fan inputs are switched through the chip's GPIO:
    // the template writes the GPIO to choose which fan it reads. HardwareCockpit
    // writes nothing to choose a reading (ADR-0087), so the names stand and
    // the switching does not.
    match: /^(readFan|postUpdate|mutex)\s*=/,
    why: "GPIO fan multiplexing on ASRock boards: a write to read, which ADR-0087 rules out",
  },
  {
    match: /^(byte\?|int\[\])\s+\w+\s*=/,
    why: "part of the GPIO fan multiplexing",
  },
  {
    match: /^System\.Diagnostics\.Debug\.Assert\(/,
    why: "an assertion of the template's own build",
  },
  {
    // `GetASRockConfiguration` waits on ASRock's own mutex and reads three
    // more fans only when it gets it, through the GPIO switching above.
    // HardwareCockpit takes no such mutex, so the wait stays unmet and those three
    // fans unnamed.
    match: /^try$/,
    why: "the wait on ASRock's own mutex, which only the GPIO-switched fans need",
  },
];

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

function lex(text) {
  const tokens = [];
  let at = 0;
  let line = 1;
  const push = (kind, value, start) => tokens.push({ kind, value, line, start });
  while (at < text.length) {
    const ch = text[at];
    if (ch === "\n") {
      line++;
      at++;
      continue;
    }
    if (/\s/.test(ch)) {
      at++;
      continue;
    }
    if (text.startsWith("//", at)) {
      while (at < text.length && text[at] !== "\n") at++;
      continue;
    }
    if (text.startsWith("/*", at)) {
      const end = text.indexOf("*/", at + 2);
      for (let i = at; i < end; i++) if (text[i] === "\n") line++;
      at = end + 2;
      continue;
    }
    const start = at;
    if (ch === '"' || (ch === "$" && text[at + 1] === '"')) {
      const interpolated = ch === "$";
      at += interpolated ? 2 : 1;
      let value = "";
      while (text[at] !== '"') {
        if (text[at] === "\\") {
          const next = text[at + 1];
          value += next === "n" ? "\n" : next === "t" ? "\t" : next;
          at += 2;
        } else {
          value += text[at++];
        }
      }
      at++;
      push(interpolated ? "istring" : "string", value, start);
      continue;
    }
    if (/[0-9]/.test(ch)) {
      const match = /^(0x[0-9A-Fa-f]+|[0-9]+(\.[0-9]+)?)[fFmMdD]?/.exec(text.slice(at));
      at += match[0].length;
      push("number", Number(match[1]), start);
      continue;
    }
    if (/[A-Za-z_]/.test(ch)) {
      const match = /^[A-Za-z_][A-Za-z_0-9]*/.exec(text.slice(at));
      at += match[0].length;
      push("ident", match[0], start);
      continue;
    }
    const two = text.slice(at, at + 2);
    if (["==", "!=", "<=", ">=", "&&", "||", "++", "--", "=>", "+=", "-=", "<<", ">>"].includes(two)) {
      at += 2;
      push("punct", two, start);
      continue;
    }
    at++;
    push("punct", ch, start);
  }
  push("eof", null, at);
  return tokens;
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

class Parser {
  constructor(tokens, text, file) {
    this.tokens = tokens;
    this.text = text;
    this.file = file;
    this.at = 0;
  }
  peek(offset = 0) {
    return this.tokens[this.at + offset];
  }
  next() {
    return this.tokens[this.at++];
  }
  is(value, offset = 0) {
    const token = this.peek(offset);
    return (token.kind === "punct" || token.kind === "ident") && token.value === value;
  }
  expect(value) {
    const token = this.next();
    if (token.value !== value) {
      this.fail(token, `expected "${value}", found "${token.value}"`);
    }
    return token;
  }
  fail(token, why) {
    throw new Error(`${this.file}:${token.line}: ${why}`);
  }

  /** Skips to the `;` that ends the statement at this depth, and says its text. */
  skipStatement() {
    const first = this.peek();
    let depth = 0;
    for (;;) {
      const token = this.next();
      if (token.kind === "eof") this.fail(first, "statement without an end");
      if (token.value === "(" || token.value === "{" || token.value === "[") depth++;
      if (token.value === ")" || token.value === "}" || token.value === "]") depth--;
      if (depth === 0 && token.value === ";") {
        return this.text.slice(first.start, token.start + 1);
      }
    }
  }

  block() {
    this.expect("{");
    const statements = [];
    while (!this.is("}")) statements.push(this.statement());
    this.expect("}");
    return { type: "block", statements };
  }

  statement() {
    const token = this.peek();
    const line = token.line;
    if (this.is("{")) return this.block();
    if (this.is("switch")) {
      this.next();
      this.expect("(");
      const subject = this.expression();
      this.expect(")");
      this.expect("{");
      const sections = [];
      while (!this.is("}")) {
        const labels = [];
        while (this.is("case") || this.is("default")) {
          if (this.next().value === "default") {
            this.expect(":");
            labels.push({ default: true });
          } else {
            let pattern;
            if (this.is("var") && this.peek(1).value === "_") {
              this.next();
              this.next();
              pattern = { discard: true };
            } else {
              pattern = this.expression();
            }
            let when = null;
            if (this.is("when")) {
              this.next();
              when = this.expression();
            }
            this.expect(":");
            labels.push({ pattern, when });
          }
        }
        const statements = [];
        while (!this.is("case") && !this.is("default") && !this.is("}")) {
          statements.push(this.statement());
        }
        sections.push({ labels, statements });
      }
      this.expect("}");
      return { type: "switch", subject, sections, line };
    }
    if (this.is("if")) {
      this.next();
      this.expect("(");
      const condition = this.expression();
      this.expect(")");
      const then = this.statement();
      let otherwise = null;
      if (this.is("else")) {
        this.next();
        otherwise = this.statement();
      }
      return { type: "if", condition, then, otherwise, line };
    }
    if (this.is("for")) {
      this.next();
      this.expect("(");
      this.expect("int");
      const variable = this.next().value;
      this.expect("=");
      const from = this.expression();
      this.expect(";");
      const left = this.next().value;
      this.expect("<");
      const bound = this.expression();
      this.expect(";");
      const stepped = this.next().value;
      this.expect("++");
      this.expect(")");
      if (left !== variable || stepped !== variable) this.fail(token, "a for loop of another shape");
      const body = this.statement();
      return { type: "for", variable, from, bound, body, line };
    }
    if (this.is("break")) {
      this.next();
      this.expect(";");
      return { type: "break", line };
    }
    if (this.is("return")) {
      this.next();
      if (!this.is(";")) this.expression();
      this.expect(";");
      return { type: "return", line };
    }
    if (this.is("foreach")) {
      const text = this.skipForeach();
      return { type: "opaque", text, line };
    }
    // A plain local: `bool exclusiveAccess = false;`, `int fanIndex = 0;`.
    if ((this.is("bool") || this.is("int")) && this.peek(1).kind === "ident" && this.is("=", 2)) {
      this.next();
      const name = this.next().value;
      this.next();
      const value = this.expression();
      this.expect(";");
      return { type: "declare", name, value, line };
    }
    // `try { … } catch (…) { … }`: read past as a whole, and judged by
    // `SKIPPED` as the word `try`.
    if (this.is("try")) {
      this.next();
      this.block();
      while (this.is("catch")) {
        this.next();
        if (this.is("(")) {
          let depth = 0;
          do {
            const token = this.next();
            if (token.value === "(") depth++;
            if (token.value === ")") depth--;
          } while (depth > 0);
        }
        this.block();
      }
      return { type: "opaque", text: "try", line };
    }
    // A declaration of a string array, with or without its values.
    if (this.is("string") && this.is("[", 1) && this.is("]", 2)) {
      this.next();
      this.next();
      this.next();
      const name = this.next().value;
      let value = null;
      if (this.is("=")) {
        this.next();
        value = this.expression();
      }
      this.expect(";");
      return { type: "declare", name, value, line };
    }
    // `name = [ ... ];` or a call; anything else is opaque.
    const save = this.at;
    try {
      const expression = this.expression();
      if (this.is("=")) {
        this.next();
        const value = this.expression();
        this.expect(";");
        return { type: "assign", target: expression, value, line };
      }
      this.expect(";");
      return { type: "expression", expression, line };
    } catch {
      this.at = save;
      const text = this.skipStatement();
      return { type: "opaque", text, line };
    }
  }

  skipForeach() {
    const first = this.peek();
    this.next();
    this.expect("(");
    let depth = 1;
    while (depth > 0) {
      const token = this.next();
      if (token.value === "(") depth++;
      if (token.value === ")") depth--;
    }
    const body = this.statement();
    void body;
    return this.text.slice(first.start, this.peek(-1).start + 1);
  }

  // Expressions, by precedence.
  expression() {
    return this.or();
  }
  or() {
    let left = this.and();
    while (this.is("||")) {
      this.next();
      left = { type: "binary", op: "||", left, right: this.and() };
    }
    return left;
  }
  and() {
    let left = this.equality();
    while (this.is("&&")) {
      this.next();
      left = { type: "binary", op: "&&", left, right: this.equality() };
    }
    return left;
  }
  equality() {
    let left = this.relation();
    while (this.is("==") || this.is("!=")) {
      const op = this.next().value;
      left = { type: "binary", op, left, right: this.relation() };
    }
    return left;
  }
  relation() {
    let left = this.additive();
    while (this.is("<") || this.is(">") || this.is("<=") || this.is(">=")) {
      const op = this.next().value;
      left = { type: "binary", op, left, right: this.additive() };
    }
    return left;
  }
  additive() {
    let left = this.unary();
    while (this.is("+") || this.is("-")) {
      const op = this.next().value;
      left = { type: "binary", op, left, right: this.unary() };
    }
    return left;
  }
  unary() {
    if (this.is("-")) {
      this.next();
      return { type: "negate", operand: this.unary() };
    }
    if (this.is("!")) {
      this.next();
      return { type: "not", operand: this.unary() };
    }
    return this.postfix();
  }
  postfix() {
    let expression = this.primary();
    for (;;) {
      if (this.is(".")) {
        this.next();
        expression = { type: "member", object: expression, name: this.next().value };
      } else if (this.is("(")) {
        this.next();
        const args = this.arguments(")");
        expression = { type: "call", callee: expression, args };
      } else if (this.is("[")) {
        this.next();
        const index = this.expression();
        this.expect("]");
        expression = { type: "index", object: expression, index };
      } else {
        return expression;
      }
    }
  }
  arguments(close) {
    const args = [];
    while (!this.is(close)) {
      if (this.is("ref") || this.is("out")) this.next();
      if (this.peek().kind === "ident" && this.is(":", 1)) {
        const name = this.next().value;
        this.next();
        args.push({ type: "named", name, value: this.expression() });
      } else {
        args.push(this.expression());
      }
      if (this.is(",")) this.next();
    }
    this.expect(close);
    return args;
  }
  primary() {
    const token = this.next();
    if (token.kind === "number") return { type: "literal", value: token.value };
    if (token.kind === "string") return { type: "literal", value: token.value };
    if (token.kind === "istring") return { type: "interpolated", parts: interpolation(token) };
    if (token.value === "(") {
      const inner = this.expression();
      this.expect(")");
      return inner;
    }
    if (token.value === "[") {
      return { type: "array", items: this.arguments("]") };
    }
    if (token.value === "new") {
      const kind = this.next().value;
      this.expect("(");
      return { type: "new", kind, args: this.arguments(")") };
    }
    if (token.kind === "ident") {
      if (token.value === "true" || token.value === "false") {
        return { type: "literal", value: token.value === "true" };
      }
      return { type: "name", name: token.value };
    }
    this.fail(token, `unexpected "${token.value}"`);
  }
}

/** The parts of an interpolated string, each `{…}` parsed as an expression. */
function interpolation(token) {
  const parts = [];
  const pattern = /\{([^}]*)\}/g;
  let last = 0;
  for (const match of token.value.matchAll(pattern)) {
    parts.push({ text: token.value.slice(last, match.index) });
    const parser = new Parser(lex(match[1]), match[1], "interpolation");
    parts.push({ expression: parser.expression() });
    last = match.index + match[0].length;
  }
  parts.push({ text: token.value.slice(last) });
  return parts;
}

/** The methods of a class, by name: their parameters and their bodies. */
function methods(text, file) {
  const tokens = lex(text);
  const found = new Map();
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i];
    if (token.value !== "static" || tokens[i + 1].value !== "void") continue;
    const name = tokens[i + 2].value;
    // The parameters: the last identifier before each `,` or the closing `)`.
    let at = i + 3;
    if (tokens[at].value !== "(") continue;
    const parameters = [];
    let depth = 0;
    let previous = null;
    for (;; at++) {
      const t = tokens[at];
      if (t.value === "(") depth++;
      else if (t.value === ")") {
        depth--;
        if (depth === 0) {
          if (previous !== null) parameters.push(previous);
          break;
        }
      } else if (t.value === "," && depth === 1) {
        parameters.push(previous);
        previous = null;
      } else if (t.kind === "ident") {
        previous = t.value;
      }
    }
    const parser = new Parser(tokens, text, file);
    parser.at = at + 1;
    const body = parser.block();
    const source = text.slice(tokens[at + 1].start, parser.peek(-1).start + 1);
    found.set(name, { parameters, body, source });
  }
  return found;
}

// ---------------------------------------------------------------------------
// The enumerations
// ---------------------------------------------------------------------------

/** `name = value` or bare names of a C# enum, in order. */
function enumeration(text, name) {
  const body = new RegExp(`enum ${name}[^{]*\\{([\\s\\S]*?)\\}`).exec(text)[1];
  const values = [];
  let next = 0;
  for (const raw of body.split("\n")) {
    const line = raw.replace(/\/\/.*$/, "").trim().replace(/,$/, "");
    if (line === "" || line.startsWith("[")) continue;
    const [key, value] = line.split("=").map((part) => part.trim());
    const number = value === undefined ? next : Number(value);
    values.push({ name: key, value: number });
    next = number + 1;
  }
  return values;
}

const chips = enumeration(read("Lpc", "Chip.cs"), "Chip");
const makers = enumeration(read("Manufacturer.cs"), "Manufacturer").map((each) => each.name);
const models = enumeration(read("Model.cs"), "Model").map((each) => each.name);

/** How `Identification.cs` matches a firmware string, in its order. */
function matchers(text, method, enumName) {
  const body = new RegExp(`public static ${enumName} ${method}\\(string name\\)([\\s\\S]*?)\\n    \\}`).exec(text)[1];
  const found = [];
  let pending = [];
  for (const raw of body.split("\n")) {
    // A comment at the end of a line says which board revision it is; the
    // string before it is what counts.
    const line = raw.replace(/\s*\/\/.*$/, "").trim();
    let match;
    if ((match = /^case var _ when name\.(Equals|StartsWith)\("((?:[^"\\]|\\.)*)", StringComparison\.OrdinalIgnoreCase\):$/.exec(line))) {
      pending.push({ how: match[1] === "Equals" ? "Equals" : "StartsWith", text: match[2] });
    } else if ((match = /^case var _ when name\.IndexOf\("((?:[^"\\]|\\.)*)", StringComparison\.OrdinalIgnoreCase\) > -1:$/.exec(line))) {
      pending.push({ how: "Contains", text: match[1] });
    } else if ((match = new RegExp(`^return ${enumName}\\.(\\w+);$`).exec(line))) {
      for (const each of pending) found.push({ ...each, value: match[1] });
      pending = [];
    } else if (line === "" || line === "{" || line === "}" || line === "switch (name)" || line === "default:") {
      continue;
    } else {
      throw new Error(`Identification.cs, ${method}: a line of another shape: ${line}`);
    }
  }
  return found;
}

const identification = read("Identification.cs");
const makerMatchers = matchers(identification, "GetManufacturer", "Manufacturer");
const modelMatchers = matchers(identification, "GetModel", "Model");

// ---------------------------------------------------------------------------
// The interpreter
// ---------------------------------------------------------------------------

const hardware = read("SuperIOHardware.cs");
const hardwareLines = hardware.split("\n");
const functions = methods(hardware, "SuperIOHardware.cs");

class Break {}
class Return {}

const COUNTS = { Voltages: "voltages", Temperatures: "temperatures", Fans: "fans", Controls: "controls" };
const LISTS = { v: "voltages", t: "temperatures", f: "fans", c: "controls" };

/** Runs the configuration for one key, and says what it made. */
function configure(chip, maker, model, index) {
  const made = { voltages: [], temperatures: [], fans: [], controls: [] };
  const skipped = new Set();
  const called = new Set();
  const guards = [];

  function evaluate(expression, scope) {
    switch (expression.type) {
      case "literal":
        return expression.value;
      case "interpolated":
        return expression.parts
          .map((part) => (part.text !== undefined ? part.text : String(evaluate(part.expression, scope))))
          .join("");
      case "array":
        return expression.items.map((item) => evaluate(item, scope));
      case "negate":
        return -evaluate(expression.operand, scope);
      case "not":
        return !evaluate(expression.operand, scope);
      case "name":
        if (scope.has(expression.name)) return scope.get(expression.name);
        throw new Error(`unknown name ${expression.name}`);
      case "member": {
        const object = expression.object;
        if (object.type === "name") {
          if (object.name === "Model") return { model: expression.name };
          if (object.name === "Manufacturer") return { maker: expression.name };
          if (object.name === "Chip") return { chip: expression.name };
          if (object.name === "superIO" && expression.name === "Chip") return { chip };
        }
        if (
          object.type === "member" &&
          object.object.type === "name" &&
          object.object.name === "superIO" &&
          expression.name === "Length" &&
          COUNTS[object.name] !== undefined
        ) {
          return { count: COUNTS[object.name] };
        }
        if (expression.name === "Length") {
          const value = evaluate(object, scope);
          if (Array.isArray(value)) return value.length;
        }
        throw new Error(`a member this reader does not know: .${expression.name}`);
      }
      case "index": {
        const array = evaluate(expression.object, scope);
        return array[evaluate(expression.index, scope)];
      }
      case "binary": {
        const left = evaluate(expression.left, scope);
        if (expression.op === "&&") return left && evaluate(expression.right, scope);
        if (expression.op === "||") return left || evaluate(expression.right, scope);
        const right = evaluate(expression.right, scope);
        switch (expression.op) {
          case "==":
            return same(left, right);
          case "!=":
            return !same(left, right);
          case "+":
            return typeof left === "string" || typeof right === "string" ? `${left}${right}` : left + right;
          case "-":
            return left - right;
          case "<":
            return less(left, right);
          case ">":
            return less(right, left);
          case "<=":
            return !less(right, left);
          case ">=":
            return !less(left, right);
        }
        throw new Error(`operator ${expression.op}`);
      }
      case "new":
        return { new: expression.kind, args: expression.args };
      default:
        throw new Error(`an expression this reader does not know: ${expression.type}`);
    }
  }

  function same(left, right) {
    if (typeof left === "object" && typeof right === "object") {
      return JSON.stringify(left) === JSON.stringify(right);
    }
    return left === right;
  }

  function less(left, right) {
    if (typeof right === "object" && right.count !== undefined) {
      // `i < superIO.Fans.Length` inside a loop is its guard; the loop
      // itself handles it. Elsewhere it would have to be known.
      throw new Error("a comparison with a count outside a loop's bound");
    }
    return left < right;
  }

  function add(list, created, scope) {
    const values = [];
    const named = {};
    for (const arg of created.args) {
      if (arg.type === "named") named[arg.name] = evaluate(arg.value, scope);
      else values.push(evaluate(arg, scope));
    }
    const [name, at] = values;
    const entry = { name, index: at, within: [...new Set(guards)] };
    if (list === "voltages") {
      if (created.new !== "Voltage") throw new Error(`v.Add(new ${created.new})`);
      let ri = 0;
      let rf = 1;
      let vf = 0;
      let hidden = false;
      if (values.length === 3 && typeof values[2] === "boolean") {
        hidden = values[2];
      } else if (values.length >= 4) {
        [ri, rf] = [values[2], values[3]];
        if (values.length >= 5) vf = values[4];
        if (values.length >= 6) hidden = values[5];
      } else if (values.length !== 2) {
        throw new Error(`new Voltage with ${values.length} plain arguments`);
      }
      if (named.ri !== undefined) ri = named.ri;
      if (named.rf !== undefined) rf = named.rf;
      if (named.vf !== undefined) vf = named.vf;
      if (named.hidden !== undefined) hidden = named.hidden;
      Object.assign(entry, { ri, rf, vf, hidden });
    } else {
      const expected = { temperatures: "Temperature", fans: "Fan", controls: "Control" }[list];
      if (created.new !== expected || values.length !== 2) {
        throw new Error(`${list}: new ${created.new} with ${values.length} arguments`);
      }
    }
    if (typeof name !== "string" || !Number.isInteger(at)) {
      throw new Error(`${list}: a name or an index that is not one`);
    }
    made[list].push(entry);
  }

  function run(statement, scope) {
    switch (statement.type) {
      case "block":
        for (const each of statement.statements) run(each, scope);
        return;
      case "switch": {
        const subject = evaluate(statement.subject, scope);
        let entered = -1;
        let fallback = -1;
        statement.sections.forEach((section, at) => {
          for (const label of section.labels) {
            if (label.default) {
              fallback = at;
              continue;
            }
            if (entered >= 0) continue;
            const fits =
              (label.pattern.discard === true || same(subject, evaluate(label.pattern, scope))) &&
              (label.when === null || evaluate(label.when, scope));
            if (fits) entered = at;
          }
        });
        const at = entered >= 0 ? entered : fallback;
        if (at < 0) return;
        try {
          for (const each of statement.sections[at].statements) run(each, scope);
        } catch (thrown) {
          if (!(thrown instanceof Break)) throw thrown;
        }
        return;
      }
      case "if":
        if (evaluate(statement.condition, scope)) run(statement.then, scope);
        else if (statement.otherwise !== null) run(statement.otherwise, scope);
        return;
      case "for": {
        const from = evaluate(statement.from, scope);
        const bound = evaluate(statement.bound, scope);
        const counted = typeof bound === "object" && bound.count !== undefined;
        const until = counted ? LOOP_LIMIT : bound;
        for (let i = from; i < until; i++) {
          const inner = new Map(scope);
          inner.set(statement.variable, i);
          if (counted) guards.push(bound.count);
          try {
            run(statement.body, inner);
          } finally {
            if (counted) guards.pop();
          }
        }
        return;
      }
      case "break":
        throw new Break();
      case "return":
        throw new Return();
      case "declare":
        scope.set(statement.name, statement.value === null ? null : evaluate(statement.value, scope));
        return;
      case "assign": {
        if (statement.target.type !== "name") throw new Error("an assignment to something other than a name");
        scope.set(statement.target.name, evaluate(statement.value, scope));
        return;
      }
      case "opaque":
      case "expression": {
        if (statement.type === "expression") {
          const expression = statement.expression;
          if (
            expression.type === "call" &&
            expression.callee.type === "member" &&
            expression.callee.name === "Add" &&
            expression.callee.object.type === "name" &&
            LISTS[expression.callee.object.name] !== undefined &&
            expression.args.length === 1
          ) {
            const created = evaluate(expression.args[0], scope);
            if (created.new === undefined) {
              throw new Error(`line ${statement.line}: ${expression.callee.object.name}.Add of something not new`);
            }
            add(LISTS[expression.callee.object.name], created, scope);
            return;
          }
          if (expression.type === "call" && expression.callee.type === "name" && functions.has(expression.callee.name)) {
            call(expression.callee.name, expression.args, scope);
            return;
          }
        }
        const text = statement.type === "opaque" ? statement.text : hardwareLines[statement.line - 1];
        const skip = SKIPPED.find((rule) => rule.match.test(text.trim()));
        if (skip !== undefined) {
          skipped.add(skip.why);
          return;
        }
        throw new Error(`line ${statement.line}: a statement this reader does not know: ${text.trim().slice(0, 100)}`);
      }
      default:
        throw new Error(`line ${statement.line}: ${statement.type}`);
    }
  }

  function call(name, args, scope) {
    called.add(name);
    const method = functions.get(name);
    const inner = new Map();
    method.parameters.forEach((parameter, at) => {
      const arg = args[at];
      if (arg === undefined) return;
      if (arg.type === "name" && ["v", "t", "f", "c", "readFan", "postUpdate", "mutex"].includes(arg.name)) {
        inner.set(parameter, arg.name);
      } else {
        inner.set(parameter, evaluate(arg, scope));
      }
    });
    inner.set("superIO", "superIO");
    try {
      run(method.body, withLists(inner));
    } catch (thrown) {
      if (!(thrown instanceof Return)) throw thrown;
    }
  }

  function withLists(scope) {
    for (const list of Object.keys(LISTS)) if (!scope.has(list)) scope.set(list, list);
    return scope;
  }

  const scope = withLists(
    new Map([
      ["superIO", "superIO"],
      ["manufacturer", { maker }],
      ["model", { model }],
      ["superIOIndex", index],
      ["index", index],
    ]),
  );
  const entry = functions.get("GetBoardSpecificConfiguration");
  // Its own prologue sets delegates and lists; those statements are skipped
  // by name, and the chip switch is what is run.
  const body = entry.body.statements.filter((statement) => statement.type === "switch");
  if (body.length !== 1) throw new Error("GetBoardSpecificConfiguration has not one switch");
  try {
    run(body[0], scope);
  } catch (thrown) {
    if (!(thrown instanceof Return)) throw thrown;
  }
  return { made, skipped: [...skipped], called: [...called] };
}

// ---------------------------------------------------------------------------
// Running it for every key
// ---------------------------------------------------------------------------

const OTHER = "*";

/**
 * The functions a function may call, read off its text: what a chip's
 * configuration can reach, whichever maker it is run for.
 */
function reachable(start) {
  const seen = new Set();
  const queue = [...start];
  while (queue.length > 0) {
    const name = queue.pop();
    if (seen.has(name)) continue;
    seen.add(name);
    for (const other of functions.keys()) {
      if (new RegExp(`\\b${other}\\(`).test(functions.get(name).source)) queue.push(other);
    }
  }
  return seen;
}

/**
 * The makers and models a chip's configuration can tell apart: those named
 * in the functions it reaches. Any other maker or model takes the same road
 * as the one the code does not name, so running it would make nothing new.
 */
function namedFor(chip) {
  const first = configure(chip, OTHER, OTHER, 0);
  const texts = [...reachable(first.called)].map((name) => functions.get(name).source).join("\n");
  // The chip's own case of the switch names makers too (ASRock, Supermicro).
  const own = chipCase(chip);
  const all = `${texts}\n${own}`;
  const names = (pattern, list) =>
    [...new Set([...all.matchAll(pattern)].map((m) => m[1]))].filter((name) => list.includes(name));
  return {
    makers: names(/Manufacturer\.(\w+)/g, makers),
    models: names(/Model\.(\w+)/g, models),
  };
}

/** The text of the chip switch's section that holds `case Chip.<chip>:`. */
function chipCase(chip) {
  const text = functions.get("GetBoardSpecificConfiguration").source;
  const at = text.search(new RegExp(`case Chip\\.${chip}:`));
  if (at < 0) return "";
  const rest = text.slice(at);
  const end = rest.search(/\n\s*break;/);
  return end < 0 ? rest : rest.slice(0, end);
}

const key = (made) => JSON.stringify(made);
const boards = [];
const reasons = new Set();
const failures = [];

// Not chips of the board: nothing, and a server's management controller,
// whose sensors come over IPMI and not from a Super I/O chip.
const chipNames = chips.filter((each) => each.name !== "Unknown" && each.name !== "IPMI");
// Chips the switch hands to the same functions, where those functions do not
// ask which chip it is, come out the same: they are run once and shared.
const runs = new Map();

for (const chip of chipNames) {
  let named;
  let signature;
  try {
    named = namedFor(chip.name);
    const called = configure(chip.name, OTHER, OTHER, 0).called;
    const texts = [...reachable(called)].map((name) => functions.get(name).source).join("\n");
    const asksChip = /superIO\.Chip\b/.test(texts);
    signature = `${[...called].sort().join(",")}|${asksChip ? chip.name : ""}|${chipCase(chip.name)}`;
  } catch (problem) {
    failures.push(`${chip.name}: ${problem.message}`);
    continue;
  }
  if (runs.has(signature)) {
    for (const row of runs.get(signature)) boards.push({ ...row, chip });
    continue;
  }
  const mine = [];
  runs.set(signature, mine);
  const namedMakers = named.makers;
  const namedModels = named.models;
  for (const index of [0, 1]) {
    let base;
    try {
      base = configure(chip.name, OTHER, OTHER, index);
    } catch (problem) {
      failures.push(`${chip.name}: ${problem.message}`);
      continue;
    }
    base.skipped.forEach((why) => reasons.add(why));
    const baseKey = key(base.made);
    const rows = [{ maker: null, models: null, made: base.made }];
    for (const maker of namedMakers) {
      const general = configure(chip.name, maker, OTHER, index);
      general.skipped.forEach((why) => reasons.add(why));
      const generalKey = key(general.made);
      if (generalKey !== baseKey) rows.push({ maker, models: null, made: general.made });
      const byResult = new Map();
      for (const model of namedModels) {
        const specific = configure(chip.name, maker, model, index);
        specific.skipped.forEach((why) => reasons.add(why));
        const specificKey = key(specific.made);
        if (specificKey === generalKey) continue;
        if (!byResult.has(specificKey)) byResult.set(specificKey, { made: specific.made, models: [] });
        byResult.get(specificKey).models.push(model);
      }
      for (const { made, models: listed } of byResult.values()) {
        rows.push({ maker, models: listed, made });
      }
    }
    for (const row of rows) {
      boards.push({ chip, index, ...row });
      mine.push({ index, ...row });
    }
  }
}

if (failures.length > 0) {
  console.error(failures.join("\n"));
  process.exit(1);
}

// Rows the second chip of a board shares with its first are not repeated.
const firstChip = new Map(
  boards.filter((row) => row.index === 0).map((row) => [`${row.chip.value}|${row.maker}|${row.models}|${key(row.made)}`, row]),
);
const distinct = boards.filter(
  (row) => row.index === 0 || !firstChip.has(`${row.chip.value}|${row.maker}|${row.models}|${key(row.made)}`),
);

// Chips with the same rows are written once, with all their identifiers.
const grouped = new Map();
for (const row of distinct) {
  const id = `${row.index}|${row.maker}|${row.models}|${key(row.made)}`;
  if (!grouped.has(id)) grouped.set(id, { ...row, chips: [] });
  const group = grouped.get(id);
  if (!group.chips.some((each) => each.value === row.chip.value)) group.chips.push(row.chip);
}

// ---------------------------------------------------------------------------
// What a Nuvoton chip's temperature index means
// ---------------------------------------------------------------------------

/**
 * The template's temperatures of a Nuvoton chip are a list of sources, per
 * chip (`Nct677X.cs`, the constructor's `_temperaturesSource`): index 0 may
 * be PECI 0, index 2 SYSTIN. A board row names those indices, and a family
 * that labels its readings by source maps the name over the source. Read
 * from the constructor's switch: the cases at its first level, the cases of
 * the switch inside the group of 67xx chips, and its `default`, which stands
 * for the group's chips no case of the inner switch names.
 */
function nuvotonSources() {
  const lines = readFileSync(join(MOTHERBOARD, "Lpc", "Nct677X.cs"), "utf8").replace(/\r\n/g, "\n").split("\n");
  const start = lines.findIndex((line) => /^ {8}switch \(chip\)$/.test(line));
  const found = new Map();
  let outer = [];
  let inner = [];
  let innerTaken = new Set();
  let lastWasLabel = { outer: false, inner: false };
  for (let at = start + 1; at < lines.length; at++) {
    const line = lines[at];
    if (/^ {8}\}$/.test(line)) break;
    let match;
    if ((match = /^ {12}case Chip\.(\w+):/.exec(line))) {
      if (!lastWasLabel.outer) {
        outer = [];
        innerTaken = new Set();
      }
      outer.push(match[1]);
      lastWasLabel = { outer: true, inner: false };
      continue;
    }
    if ((match = /^ {20}case Chip\.(\w+):/.exec(line))) {
      if (!lastWasLabel.inner) inner = [];
      inner.push(match[1]);
      lastWasLabel = { outer: false, inner: true };
      continue;
    }
    if (/^ {20}default:/.test(line)) {
      inner = outer.filter((chip) => !innerTaken.has(chip));
      lastWasLabel = { outer: false, inner: true };
      continue;
    }
    lastWasLabel = { outer: false, inner: false };
    if (/_temperaturesSource\s*=\s*(new TemperatureSourceData\[\])?\s*$|temperaturesSources\.AddRange\(/.test(line)) {
      const owners = line.startsWith(" ".repeat(24)) ? inner : outer;
      const items = [];
      for (at++; at < lines.length; at++) {
        const item = lines[at].trim();
        if (item === "{" || item === "[") continue;
        if (/^(\}|\])/.test(item)) break;
        const source = /new(?: TemperatureSourceData)?\(\s*(?:chip == Chip\.\w+ \? )?(?:Source\w+\.(\w+)|(null))/.exec(item);
        if (source === null) {
          if (item === "" || item.startsWith("//")) continue;
          throw new Error(`Nct677X.cs:${at + 1}: a temperature source of another shape: ${item}`);
        }
        items.push(source[1] ?? null);
      }
      for (const chip of owners) {
        found.set(chip, items);
        innerTaken.add(chip);
      }
    }
  }
  return found;
}

const sources = nuvotonSources();

// ---------------------------------------------------------------------------
// Writing the Rust
// ---------------------------------------------------------------------------

const rust = (text) => JSON.stringify(text);
const float = (value) => {
  const text = String(value);
  return text.includes(".") || text.includes("e") ? text : `${text}.0`;
};
const within = (entry) => {
  if (entry.within.length > 1) throw new Error(`${entry.name}: depends on two counts`);
  return entry.within.length === 0 ? "Within::Always" : `Within::${capital(entry.within[0])}`;
};
const capital = (text) => text[0].toUpperCase() + text.slice(1);

const lines = [];
for (const group of grouped.values()) {
  const { made } = group;
  const chipsText = group.chips.map((each) => `0x${each.value.toString(16).toUpperCase().padStart(4, "0")}`).join(", ");
  lines.push("    Board {");
  lines.push(`        // ${group.chips.map((each) => each.name).join(", ")}`);
  lines.push(`        chips: &[${chipsText}],`);
  lines.push(`        second: ${group.index === 1},`);
  lines.push(`        maker: ${group.maker === null ? "None" : `Some(${rust(group.maker)})`},`);
  lines.push(`        models: ${group.models === null ? "None" : `Some(&[${group.models.map(rust).join(", ")}])`},`);
  lines.push("        voltages: &[");
  for (const v of made.voltages) {
    lines.push(
      `            Rail { index: ${v.index}, name: ${rust(v.name)}, ri: ${float(v.ri)}, rf: ${float(v.rf)}, vf: ${float(v.vf)}, hidden: ${v.hidden}, within: ${within(v)} },`,
    );
  }
  lines.push("        ],");
  for (const list of ["temperatures", "fans", "controls"]) {
    lines.push(`        ${list}: &[`);
    for (const each of made[list]) {
      lines.push(`            Named { index: ${each.index}, name: ${rust(each.name)}, within: ${within(each)} },`);
    }
    lines.push("        ],");
  }
  lines.push("    },");
}

const matcherLines = (list) =>
  list.map((each) => `    (Text::${each.how}(${rust(each.text)}), ${rust(each.value)}),`).join("\n");

const header = `// SPDX-License-Identifier: MPL-2.0
//
// Generated by \`scripts/generate-board-table.mjs\` - do not edit by hand.
//
// This file contains data ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit ${commit}
//          LibreHardwareMonitorLib/Hardware/Motherboard/SuperIOHardware.cs
//            (GetBoardSpecificConfiguration and the functions it calls)
//          LibreHardwareMonitorLib/Hardware/Motherboard/Identification.cs
//            (GetManufacturer, GetModel)
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Chip.cs
//
//! The template's board table, as data (ADR-0159, point 5).
//!
//! For each Super I/O chip, board maker and board model the template knows:
//! what each voltage input is on that board and the divider in front of it,
//! which inputs are not connected, and the names of the temperatures, fans
//! and fan outputs. Run from the template's code for every combination it
//! names; a row is kept only where it differs from what a less specific key
//! gives - the chip's row for every maker, the maker's row for every model.
//!
//! The indices are the template's: what each means for a chip family, and how
//! a divider meets the readings this crate makes, is the family's business
//! (\`super::board\`).
${reasons.size > 0 ? "//!\n//! Left out of the template's code:\n" + [...reasons].map((why) => `//! - ${why}`).join("\n") + "\n" : ""}
use super::board::{Board, Named, Rail, Text, Within};

/// Board makers, as the firmware names them, in the template's order: the
/// first that fits is the maker.
pub(crate) static MAKERS: &[(Text, &str)] = &[
${matcherLines(makerMatchers)}
];

/// Board models, as the firmware names them, in the template's order.
pub(crate) static MODELS: &[(Text, &str)] = &[
${matcherLines(modelMatchers)}
];

/// What each input is, by chip, maker and model.
pub(crate) static BOARDS: &[Board] = &[
${lines.join("\n")}
];

/// What the template's temperature index means on a Nuvoton chip: the source
/// at that position of its list, \`None\` where the template reads a register
/// it names no source for (\`Nct677X.cs\`, the constructor's
/// \`_temperaturesSource\`).
pub(crate) static NUVOTON_SOURCES: &[(&[u16], &[Option<&str>])] = &[
${sourceLines()}
];
`;

function sourceLines() {
  const byList = new Map();
  for (const [chip, list] of sources) {
    const id = chips.find((each) => each.name === chip);
    if (id === undefined) throw new Error(`Nct677X.cs names a chip Chip.cs does not: ${chip}`);
    const listKey = JSON.stringify(list);
    if (!byList.has(listKey)) byList.set(listKey, { list, ids: [] });
    byList.get(listKey).ids.push(id);
  }
  return [...byList.values()]
    .map(({ list, ids }) => {
      const idText = ids.map((each) => `0x${each.value.toString(16).toUpperCase().padStart(4, "0")}`).join(", ");
      const names = list.map((name) => (name === null ? "None" : `Some(${rust(name)})`)).join(", ");
      return `    (&[${idText}], &[${names}]),`;
    })
    .join("\n");
}

const here = dirname(fileURLToPath(import.meta.url));
const target = join(here, "..", "crates", "hwcockpit-hw", "src", "motherboard", "boards.rs");
writeFileSync(target, header);
console.log(
  `${grouped.size} rows for ${new Set(distinct.map((row) => row.chip.value)).size} chip identifiers, ${makerMatchers.length} maker and ${modelMatchers.length} model strings -> ${target}`,
);
