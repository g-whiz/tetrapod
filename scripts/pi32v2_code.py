"""What the checkers of linked pi32v2 code share: the tools of LLVM, the lines that
llvm-objdump prints, and the tables of jumps. This is a module and not a checker."""

import re
import struct
import subprocess
import tempfile
from pathlib import Path

# The start and the end of the registers through which code reaches the flash.
SPI0 = (0x11C00, 0x11D00)
FLASH_CONTROLLER = (0x40200, 0x40400)

LINE = re.compile(r"^\s*([0-9a-f]+):\s+(.*?)\s*$")
# What llvm-objdump prints besides the instructions.
OTHER_LINE = re.compile(r"|.*:\s+file format \S+|Disassembly of section .*:|[0-9a-f]+ <.*>:")
# The name of the target of a jump, and not a comparison.
LABEL = re.compile(r"\s*<[^<>=\s]+>\s*$")
TABLE = re.compile(r"tb([bh]) \[r\d+\]")
# A jump, and its condition if it has one. The s stands for a comparison with a sign.
JUMP = re.compile(r"(ifs? \(.*\) )?goto (-?\d+)\b.*")
# A condition that covers the next instructions, and a loop over them.
BLOCK = re.compile(r"if\w* \(.*\) \{")
REPEAT = re.compile(r"rep (\d+) \S+ \{")
# The places that a routine of the flash driver marks, and what each mark says: the address is
# in registers, or SPI0 has a byte of it.
MARKS = ".vave_address_marks"
TAKEN, SENT = 0, 1


class Rejection(Exception):
    pass


def tool(directory, name, *arguments):
    command = [f"{directory}/{name}", *arguments]
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def read_marks(tools, elf):
    if not re.search(rf"^{re.escape(MARKS)}\s", tool(tools, "llvm-size", "--format=sysv", elf), re.MULTILINE):
        raise Rejection(f"it has no section {MARKS}")
    with tempfile.TemporaryDirectory() as work:
        path = Path(work, "marks")
        path.touch()
        tool(tools, "llvm-objcopy", f"--dump-section={MARKS}={path}", elf, "/dev/null")
        found = path.read_bytes()
    if len(found) % 8:
        raise Rejection(f"its section {MARKS} has {len(found)} bytes")
    marks = {}
    for place, kind in struct.iter_unpack("<II", found):
        if kind not in (TAKEN, SENT) or marks.setdefault(place, kind) != kind:
            raise Rejection(f"the mark at {place:#x} has no clear kind")
    return marks


def find_routine(tools, elf, name):
    for line in tool(tools, "llvm-nm", "--print-size", elf).splitlines():
        match line.split():
            case [start, size, _, symbol] if symbol == name:
                return int(start, 16), int(start, 16) + int(size, 16)
    raise Rejection(f"it holds no {name} with a size")


def instructions(text, end):
    """Yields the address, the text, and the address after it of each instruction in the
    output of llvm-objdump, which ends at an address. The output needs the option
    --disassemble-zeroes, because one line stands for a run of zeros without it."""
    found = []
    for line in text.splitlines():
        if match := LINE.match(line):
            found.append((int(match[1], 16), match[2].removesuffix("#").rstrip()))
        elif not OTHER_LINE.fullmatch(line):
            raise Rejection(f"its disassembly holds the unknown line {line!r}")
    ends = [place for place, _ in found[1:]] + [end]
    for (place, instruction), after in zip(found, ends):
        yield place, instruction, after


def disassemble(directory, elf, start, end, *options):
    """Yields the instructions of a file between two addresses, as instructions does."""
    text = tool(
        directory, "llvm-objdump", *options, "--disassemble-zeroes", "--no-show-raw-insn",
        f"--start-address={start}", f"--stop-address={end}", elf,
    )
    return instructions(text, end)


def read_bytes(elf, place, size):
    """Returns the bytes at an address of a 32-bit file. llvm-objdump prints whole sections here,
    whatever addresses it gets."""
    file = Path(elf).read_bytes()
    (table,), (entry, count) = struct.unpack_from("<I", file, 32), struct.unpack_from("<HH", file, 46)
    for number in range(count):
        _, kind, flags, address, offset, length = struct.unpack_from("<6I", file, table + number * entry)
        # Only a section of the program that has bytes in the file.
        if kind == 1 and flags & 2 and address <= place and place + size <= address + length:
            return file[offset + place - address :][:size]
    raise Rejection(f"it holds nothing at {place:#x}")


def conditional_parts(decode, word, place, after):
    """Returns the two places where the code goes on at a condition that covers the next
    instructions, the last instruction of each part, and the place behind them. The last four
    bits of the first word hold the numbers of instructions. decode returns the text of an
    instruction and the address after it."""
    starts, lasts, end = [], [], after
    for count in (word >> 30) + 1, word >> 28 & 3:
        if count:
            starts.append(end)
        for _ in range(count):
            last = end
            text, end = decode(end)
            if BLOCK.fullmatch(text) or REPEAT.fullmatch(text):
                raise Rejection(f"one condition covers another at {place:#x}")
        if count:
            lasts.append(last)
    return [*starts, end][:2], lasts, end


def table_targets(read, start, kind, first, end, reached):
    """Yields the place and the size of each entry in a table of distances for a tbb or
    a tbh, and its target, or None for a zero. read returns the bytes at an address. The
    table ends before the first of its targets, before code that another path reaches,
    and before an entry that leads out of the function from first to end. An entry too
    many can only reject a good program."""
    size, place, limit = (1 if kind == "b" else 2), start, end
    while place + size <= limit and place not in reached:
        entry = int.from_bytes(read(place, size), "little")
        target = start + 2 * entry if entry else None
        # A table of bytes may end with a zero that fills up the halfword.
        if entry:
            if not first <= target < end:
                break
            limit = min(limit, target)
        yield place, size, target
        place += size
