"""Packs shapes with 4 bits of coverage for each pixel, as crates/vave-canvas/src/packed.rs unpacks them.

Each pixel is a row of decisions, whose chances follow from the pixels before it: whether it is
empty, whether it is full, whether it is equal to one of four pixels nearby, and else its four
bits. A range coder turns the decisions into bytes. The chance of a decision has a sum of small
numbers as its logarithm, one for each pixel that counts. All these numbers together are the model."""

import math

# A sum of the model is a natural logarithm of the odds in this many parts.
STEPS = 4
LEAST, MOST = -32, 31
CHANCES = [round(4096 / (1 + math.exp(-odds / STEPS))) for odds in range(LEAST, MOST + 1)]

OUTSIDE = 16
EMPTY, INNER, FULL = 0, 1, 2
KINDS = [EMPTY] + [INNER] * 14 + [FULL, EMPTY]

NEIGHBOURS = 9
# The number of entries of each table of the model.
TABLES = {
    "empty": [17] * NEIGHBOURS + [27],
    "full": [17] * NEIGHBOURS + [27],
    "equal": [32],
    "bits": [144],
}
# The bits of a record: x, y, the width, the height, the turn, and the advance.
FIELDS = ((4, 8), (6, 32), (7, 0), (7, 0), (3, 0), (5, 0))


def decisions(rows, width):
    """Yields for each decision its table, its entries in it, and the answer."""
    seen = [0] * 4
    blank = [OUTSIDE] * (width + 4)
    above, above_2 = blank, blank
    for number, row in enumerate(rows):
        opposite = rows[len(rows) - 1 - number] if len(rows) - 1 - number < number else blank
        present = blank[:]
        for x, value in enumerate(row):
            left_2, left = present[x : x + 2]
            above_left, over, above_right, above_right_2 = (above + [OUTSIDE])[x + 1 : x + 5]
            over_2 = above_2[x + 2]
            mirrored = present[width + 1 - x]
            across = opposite[x]
            sides = KINDS[left] * 9 + KINDS[over] * 3 + KINDS[above_right]
            entries = (left, over, above_left, above_right, left_2, over_2, above_right_2, mirrored, across, sides)
            present[x + 2] = value
            yield "empty", entries, value == 0
            if value == 0:
                continue
            yield "full", entries, value == 15
            if value == 15:
                continue
            tried = set()
            pairs = ((over, over_2), (mirrored, left), (across, left), (left, above_left))
            for place, (guess, other) in enumerate(pairs):
                if not 0 < guess < 15 or guess in tried:
                    continue
                tried.add(guess)
                is_equal = guess == value
                yield "equal", (place * 8 + seen[place] * 2 + (guess == other),), is_equal
                seen[place] = (seen[place] * 2 + is_equal) & 3
                if is_equal:
                    break
            else:
                node = 1
                for shift in (3, 2, 1, 0):
                    bit = value >> shift & 1
                    yield "bits", ((KINDS[left] * 3 + KINDS[over]) * 16 + node,), bool(bit)
                    node = node * 2 + bit
        above_2, above = above, present


def chance(model, table, entries):
    """Returns the chance of a yes in 4096 parts."""
    odds = sum(part[entry] for part, entry in zip(model[table], entries))
    if not -128 <= odds < 128:
        raise ValueError("a sum of the model does not fit into a byte")
    return CHANCES[max(LEAST, min(MOST, odds)) - LEAST]


def turned(rows, turn):
    """Returns the picture that is packed for a shape: bit 2 of `turn` swaps rows and columns, and
    then bit 1 turns it upside down, and bit 0 mirrors it."""
    if turn & 4:
        rows = [list(column) for column in zip(*rows)]
    if turn & 2:
        rows = rows[::-1]
    if turn & 1:
        rows = [row[::-1] for row in rows]
    return rows


def width_of(rows):
    return len(rows[0]) if rows else 0


# The cost of a yes for each chance in 4096 parts, in parts of a bit. Whole numbers give the same
# choice on every computer.
COSTS = [0] + [round(-math.log2(chance / 4096) * 4096) for chance in range(1, 4096)]


def cost(model, rows):
    total = 0
    for table, entries, answer in decisions(rows, width_of(rows)):
        part = chance(model, table, entries)
        total += COSTS[part if answer else 4096 - part]
    return total


def best_turn(model, rows):
    return min(range(8), key=lambda turn: cost(model, turned(rows, turn)))


def encoded(model, rows, rest):
    """Returns the bytes of a picture. `rest` is what follows them, which the decoder reads too."""
    low, size, length = 0, 0xFFFF_FFFF, 4
    for table, entries, answer in decisions(rows, width_of(rows)):
        bound = (size >> 12) * chance(model, table, entries)
        if answer:
            size = bound
        else:
            low, size = low + bound, size - bound
        while size < 1 << 24:
            low, size, length = low << 8, size << 8, length + 1
    for count in range(length + 1):
        free = length - count
        tail = int.from_bytes((rest + bytes(free))[:free], "big")
        first = max(0, -((tail - low) >> 8 * free))
        if (first << 8 * free) + tail < low + size and first < 1 << 8 * count:
            return first.to_bytes(count, "big")
    raise AssertionError("the whole number always fits")


def record(x, y, width, height, turn, advance):
    word = 0
    for (bits, offset), value in zip(FIELDS, (x, y, width, height, turn, advance), strict=True):
        value += offset
        if not 0 <= value < 1 << bits:
            raise ValueError(f"{value - offset} does not fit into {bits} bits")
        word = word << bits | value
    return word


def pack(model, shapes):
    """Packs shapes, each as x, y, its rows, and its advance. Returns their records, the numbers of
    bytes of each, and the bytes of all."""
    records, lengths, data = [], [], b""
    for x, y, rows, advance in reversed(shapes):
        turn = best_turn(model, rows)
        part = encoded(model, turned(rows, turn), data) if rows else b""
        data = part + data
        records.append(record(x, y, width_of(rows), len(rows), turn, advance))
        lengths.append(len(part))
    return records[::-1], lengths[::-1], data


def fitted(counts, sweeps=25, damping=0.02):
    """Returns the tables with which the counted answers take the fewest bits."""
    model = {}
    for name, sizes in TABLES.items():
        entries = list(counts[name])
        yes = [counts[name][entry][1] for entry in entries]
        all_answers = [sum(counts[name][entry]) for entry in entries]
        columns = list(zip(*entries))
        parts = [[0.0] * size for size in sizes]
        odds = [0.0] * len(entries)
        for _ in range(sweeps):
            for part, column in zip(parts, columns):
                slopes, bends = [0.0] * len(part), [damping] * len(part)
                for entry, value, number, hits in zip(column, odds, all_answers, yes):
                    share = 1 / (1 + math.exp(-value))
                    slopes[entry] += hits - number * share
                    bends[entry] += number * share * (1 - share)
                changes = []
                for entry, old in enumerate(part):
                    change = max(-1.0, min(1.0, (slopes[entry] - damping * old) / bends[entry]))
                    part[entry] = max(-7.9, min(7.9, old + change))
                    changes.append(part[entry] - old)
                odds = [value + changes[entry] for value, entry in zip(odds, column)]
        model[name] = [[round(value * STEPS) for value in part] for part in parts]
    return model


def train(pictures, rounds=4):
    """Finds a model for these pictures, in turn with the best turn of each."""
    turns = [0] * len(pictures)
    model = None
    for _ in range(rounds):
        counts = {name: {} for name in TABLES}
        for rows, turn in zip(pictures, turns):
            rows = turned(rows, turn)
            for table, entries, answer in decisions(rows, width_of(rows)):
                counts[table].setdefault(entries, [0, 0])[answer] += 1
        model = fitted(counts)
        turns = [best_turn(model, rows) for rows in pictures]
    return model
