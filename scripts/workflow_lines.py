"""Reads a GitHub Actions workflow line by line, for the checkers of workflows."""

import re

import rust_lexer

KEY = re.compile(r"""^(\s*)((?:-\s+)?)(["']?)([A-Za-z0-9_-]+)\3\s*:(?:\s+(.*))?$""")
BLOCK_SCALAR = re.compile(r"^[|>][0-9+-]*$")
FOREIGN_BREAK = re.compile("\r(?!\n)|[\x85\u2028\u2029]")
PROPERTIES = re.compile(r"^(?:[&!]\S*(?:\s+|$))+")
QUOTED = re.compile(r"""^(?:'(?:[^']|'')*'|"(?:[^"\\]|\\.)*")$""")
HIDING_ESCAPE = re.compile(r"\\[xuU]")
FLOW_USES = re.compile(r"(^|[^A-Za-z0-9_-])uses([^A-Za-z0-9_-]|$)")
FLOW_ALIAS = re.compile(r"[\[{,:?\s]\*")
MAPPING_VALUE = re.compile(r":(\s|$)")


def unquoted_characters(line):
    quote = None
    index = 0
    while index < len(line):
        character = line[index]
        if quote:
            if quote == '"' and character == "\\":
                index += 1
            elif character == quote:
                if quote == "'" and line.startswith("''", index):
                    index += 1
                else:
                    quote = None
        elif character in "'\"" and (index == 0 or line[index - 1] in " \t[{,:"):
            quote = character
        else:
            yield index, character
        index += 1


def strip_comment(line):
    for index, character in unquoted_characters(line):
        if character == "#" and (index == 0 or line[index - 1] in " \t"):
            return line[:index].rstrip()
    return line.rstrip()


def flow_end(value):
    depth = 0
    for index, character in unquoted_characters(value):
        if character in "[{":
            depth += 1
        elif character in "]}":
            depth -= 1
            if depth == 0:
                return index + 1
    return None


def unreadable_value(value):
    value = PROPERTIES.sub("", value)
    if value[:1] in ("'", '"'):
        if not QUOTED.match(value):
            return "a quoted scalar continues on the next line or has text after it"
        if value[0] == '"' and HIDING_ESCAPE.search(value):
            return "a quoted scalar holds a character escape"
    elif value[:1] in ("[", "{"):
        if flow_end(value) != len(value):
            return "a flow collection continues on the next line or has text after it"
        if HIDING_ESCAPE.search(value):
            return "a flow collection holds a character escape"
        if FLOW_USES.search(value) or FLOW_ALIAS.search(value):
            return "a flow collection holds uses or an alias"
    elif value[:1] in ("|", ">"):
        return "a block scalar has a tag, an anchor, or an unknown header"
    elif MAPPING_VALUE.search(value) or value.startswith(("? ", "- ")) or value in ("?", "-"):
        return "a key is not at the start of its line"
    return None


def unquote(value):
    if len(value) >= 2 and value[0] == value[-1] and value[0] in "'\"":
        return value[1:-1]
    return value


def logical_lines(text, findings):
    if text.startswith(rust_lexer.BOM):
        text = text[1:]
    block_indent = None
    for number, raw in enumerate(text.split("\n"), start=1):
        if FOREIGN_BREAK.search(raw + "\n"):
            findings.append((number, "cannot read the line: it holds a line break other than a line feed"))
        raw = raw.rstrip("\r")
        indent = len(raw) - len(raw.lstrip(" "))
        if block_indent is not None:
            if not raw.strip() or indent > block_indent:
                continue
            block_indent = None
        line = strip_comment(raw)
        if not line.strip() or line in ("---", "..."):
            continue
        match = KEY.match(line)
        if match:
            column = len(match.group(1)) + len(match.group(2))
            key = match.group(4)
            value = (match.group(5) or "").strip()
        else:
            column = indent
            key = None
            value = line.strip()
            if value != "-" and not value.startswith("- "):
                findings.append((number, "cannot read the line: it is neither a key nor a list item in block style"))
                yield number, column, key, value
                continue
            value = value[1:].strip()
        if BLOCK_SCALAR.match(value):
            block_indent = column
            value = ""
        reason = unreadable_value(value)
        if reason:
            findings.append((number, f"cannot read the line: {reason}"))
        yield number, column, key, value
