"""The checks of CI: their groups, the files that need them all, and how jobs share the work."""

import json
import re
import subprocess
from dataclasses import dataclass, field
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
TIMES = "scripts/ci-times.txt"
DOCUMENTS = r"(AGENTS|CLAUDE)\.md|docs/.+\.md"
# What a branch may change and still be merged after the quick checks alone, because it can
# neither damage the unit nor lose a project. Every other file, also a new one, asks for the
# complete set before the merge. The list of the code in RAM is left out for its memory layout,
# vave-project for the store, the files of vave-demo that save and open a project in it, and the scripts and the parts of the runner with which the flash
# gate checks an image for that gate. Three programs of vave-firmware run only in the emulator. The recipes only call the scripts.
HARMLESS = (
    rf"{DOCUMENTS}"
    r"|justfile|\.github/workflows/.+|\.config/nextest\.toml|\.pre-commit-config\.yaml|\.claude/.+"
    r"|(clippy|deny|taplo|typos)\.toml|scripts/ci-(run|scope|shard|times\.txt)|scripts/ci_plan\.py"
    r"|scripts/self-test-.+|scripts/fixtures/.+"
    r"|scripts/check-(breaks-files|ci-jobs|commit-message|doc-headings|doc-references|doctest-attributes"
    r"|feature-docs|lint-tables|prose|rust-comments|same-image|shell|workflow-pins)"
    r"|scripts/(claude-hook-prose|device-size|host-cargo|host-tests|interface-map|interface-page|interface-shapes|justfile-recipes"
    r"|merge-branch|page-common\.bash|prose-wordlist\.txt|publish-page|rust-comment-exceptions\.txt"
    r"|rust_lexer\.py|serve-page|shape-model\.json|song-times-table|version-number|workflow_lines\.py|worktree-prune|worktrees\.bash)"
    r"|tools/vave-emulator-runner/src/(cost|cost_table|display_watch|drawing|lib|prototype|scene_setup|scenes|song_times|step_times)\.rs"
    r"|tools/vave-emulator-runner/tests/.+"
    r"|(?!crates/vave-demo/src/(keeper|stored)\.rs)crates/vave-(canvas|demo|dsp|engine|kernels|mod|samples|seq|ui|web)/(src|tests|examples|benches)/.+"
    r"|crates/vave-firmware/src/(drawing_cost\.rs|dsp_check\.rs|prototype/.+)"
    r"|docs/design/interface-map\.toml|assets/.+|tools/emulator-page/.+"
)
# The patterns with which git leaves the documents out of the working tree.
HIDDEN = ("/*", "!/AGENTS.md", "!/CLAUDE.md", "!/docs/**/*.md")
# What the self-tests of scripts in throwaway repositories do not read. Their job hides these
# directories, so a test that reads one fails there.
UNREAD = ("crates", "assets", "tools/emulator-page")
QUICK = "quick"
SCRIPTS_GROUP = "scripts"
BUILDS_GROUP = "builds"
STORE_GROUP = "store"
# Runs once a day and by hand, not for a push.
DAILY = "daily"


@dataclass(frozen=True)
class Group:
    """The recipes of just whose checks it holds, and scripts whose option --parts adds calls of
    a recipe."""

    recipes: tuple[str, ...] = ()
    parts: tuple[tuple[str, str], ...] = ()


# The complete set is all of them.
GROUPS = {
    QUICK: Group(("check-code", "check-device-builds", "check-device-short")),
    "device": Group(("check-device-images",)),
    "recovery": Group(
        ("check-device-self-test-images",),
        parts=(("scripts/check-device-package", "check-device-package-image"),),
    ),
    "self-tests": Group(("check-self-tests",)),
    SCRIPTS_GROUP: Group(("check-script-tests",)),
    BUILDS_GROUP: Group(("check-build-tests",)),
    STORE_GROUP: Group(("check-store",)),
    "long": Group(("check-long",)),
    DAILY: Group(("check-daily",)),
}
# The files of which a push needs no new run of a group, beside the documents. A file that none
# of these names, also a new crate, tool, or script, starts the group. The group scripts proves
# that it does not read its files. For the other two, a change of such a file can still break a
# check, so the daily run ignores the lists, and so does FLASH_GROUPS.
UNRELATED = {
    SCRIPTS_GROUP: rf"{DOCUMENTS}|({'|'.join(UNREAD)})/.+",
    # They change copies of the firmware to see what the scripts say.
    BUILDS_GROUP: rf"{DOCUMENTS}|crates/vave-(app|canvas|demo|dsp|engine|kernels|mod|panel|project|samples|seq|ui|unit|web)/(src|tests|examples|benches)/.+"
    r"|assets/.+|tools/emulator-page/.+|tools/vave-emulator-runner/(src|tests)/.+",
    # The engine and the sequencer only fill the projects that these tests save.
    STORE_GROUP: rf"{DOCUMENTS}|crates/vave-(app|canvas|demo|dsp|engine|firmware|hal|kernels|mod|panel|ram-timing|recovery|recovery-core|samples|seq|store-check|ui|unit|web)"
    r"/(src|tests|examples|benches)/.+"
    r"|assets/.+|tools/(emulator-page|ram-reader)/.+|tools/vave-emulator-runner/(src|tests)/.+",
}
# A commit that is written to the unit needs these for its own code, whatever UNRELATED says.
FLASH_GROUPS = (BUILDS_GROUP, STORE_GROUP)
# These run for every commit, in a job of their own.
ALWAYS = ("check-documents", "check-advisories")

SLOTS = 4
# What a job may take after its setup, if more jobs can make it shorter, and the most jobs.
LIMITS = {
    QUICK: (200, 4),
    "device": (480, 3),
    "recovery": (600, 7),
    "self-tests": (600, 2),
    SCRIPTS_GROUP: (600, 1),
    BUILDS_GROUP: (600, 2),
    STORE_GROUP: (600, 4),
    "long": (600, 2),
    DAILY: (1200, 4),
}
# A check that nobody has measured.
UNKNOWN = (120, SLOTS)


class PlanError(Exception):
    pass


def output_of(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True, check=True).stdout
    except (OSError, subprocess.CalledProcessError) as error:
        raise PlanError(f"cannot run {' '.join(command)}: {getattr(error, 'stderr', None) or error}") from error


def read_recipes():
    return json.loads(output_of("just", "--dump", "--dump-format", "json"))["recipes"]


def dependencies_of(recipes, call):
    name, *arguments = call
    recipe = recipes.get(name)
    if recipe is None:
        raise PlanError(f"the justfile has no recipe {name}")
    values = dict(zip((parameter["name"] for parameter in recipe["parameters"]), arguments))
    calls = []
    for dependency in recipe["dependencies"]:
        words = [values.get(word[1]) if isinstance(word, list) and word[0] == "variable" else word for word in dependency["arguments"]]
        if not all(isinstance(word, str) for word in words):
            raise PlanError(f"cannot read an argument of {dependency['recipe']} in {name}")
        calls.append((dependency["recipe"], *words))
    return calls


def checks_of(recipes, call):
    """Returns the calls with commands that a recipe leads to, without what these need first."""
    dependencies = dependencies_of(recipes, call)
    if recipes[call[0]]["body"]:
        return [call]
    return [check for dependency in dependencies for check in checks_of(recipes, dependency)]


def needs_of(recipes, call):
    """Returns the calls that have to run before a check, in their order."""
    needs = []
    for dependency in dependencies_of(recipes, call):
        needs += needs_of(recipes, dependency)
        if recipes[dependency[0]]["body"]:
            needs.append(dependency)
    return list(dict.fromkeys(needs))


def group_checks(recipes, group):
    checks = [check for recipe in group.recipes for check in checks_of(recipes, (recipe,))]
    for script, recipe in group.parts:
        lines = [line.split() for line in output_of("bash", script, "--parts").splitlines()]
        checks += [(recipe, *words) for words in lines]
    return checks


def read_times():
    times = {}
    for line in Path(TIMES).read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            seconds, threads, *call = line.split()
            times[tuple(call)] = (int(seconds), int(threads))
    return times


@dataclass
class Shard:
    checks: list[tuple[str, ...]] = field(default_factory=list)
    needs: list[tuple[str, ...]] = field(default_factory=list)
    needs_by_check: dict[tuple[str, ...], list[tuple[str, ...]]] = field(default_factory=dict)

    def with_check(self, recipes, check):
        needs = needs_of(recipes, check)
        return Shard([*self.checks, check], list(dict.fromkeys([*self.needs, *needs])), {**self.needs_by_check, check: needs})

    def seconds(self, times):
        """Returns the time of the builds, one after the other, and of the checks beside them.
        A check starts in its turn, when what it needs is built and enough processors are free.
        A build beside a check takes no place, because its measured time holds the delay."""
        built, now = {}, 0
        for need in self.needs:
            now += times.get(need, UNKNOWN)[0]
            built[need] = now
        free = [0] * SLOTS
        for check in self.checks:
            seconds, threads = times.get(check, UNKNOWN)
            free.sort()
            ready = max((built[need] for need in self.needs_by_check[check]), default=0)
            end = max(free[threads - 1], ready) + seconds
            free[:threads] = [end] * threads
        return max(now, *free)


def split(recipes, checks, times, target, most):
    """Returns the fewest shards that end within the target, or the shortest of the most."""
    checks = sorted(checks, key=lambda check: (-times.get(check, UNKNOWN)[0], check))
    best = None
    for count in range(1, min(most, len(checks)) + 1):
        shards = [Shard() for _ in range(count)]
        for check in checks:
            grown = [shard.with_check(recipes, check) for shard in shards]
            place = min(range(count), key=lambda index: (grown[index].seconds(times), index))
            shards[place] = grown[place]
        shards = [shard for shard in shards if shard.checks]
        longest = max(shard.seconds(times) for shard in shards)
        if best is None or longest < best[0]:
            best = (longest, shards)
        if longest <= target:
            break
    return best[1] if best else []


def plan(names):
    """Returns the jobs for these groups, as the workflow takes them."""
    recipes, times = read_recipes(), read_times()
    jobs = []
    for name in names:
        shards = split(recipes, group_checks(recipes, GROUPS[name]), times, *LIMITS[name])
        for number, shard in enumerate(shards, 1):
            jobs.append(
                {
                    "name": f"{name} {number} of {len(shards)}",
                    "toolchain": any({"group": "device"} in recipes[call[0]]["attributes"] for call in (*shard.needs, *shard.checks)),
                    "seconds": shard.seconds(times),
                    "hidden": list(UNREAD) if name == SCRIPTS_GROUP else [],
                    "needs": [" ".join(need) for need in shard.needs],
                    "needs_by_check": [[" ".join(need) for need in shard.needs_by_check[check]] for check in shard.checks],
                    "checks": [" ".join(check) for check in shard.checks],
                }
            )
    return jobs


def groups_in(jobs, conclusions=("success",)):
    """Returns the groups of which a run has every job, each with one of these conclusions."""
    found = {}
    for job in jobs:
        # The name of the job that calls the workflow with the checks stands before it.
        match = re.fullmatch(r"(?:.+ / )?([a-z-]+) (\d+) of (\d+)", job["name"])
        if match and match[1] in GROUPS:
            found.setdefault(match[1], []).append((int(match[2]), int(match[3]), job["conclusion"]))
    return {
        name
        for name, shards in found.items()
        if sorted(number for number, _, _ in shards) == list(range(1, shards[0][1] + 1))
        and all(count == shards[0][1] and conclusion in conclusions for _, count, conclusion in shards)
    }
