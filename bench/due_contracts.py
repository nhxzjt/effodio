import json
import re
import subprocess
import sys
import zipfile
from pathlib import Path

MONTHS = "january february march april may june july august september october november december".split()
NAMED = "|".join(m[:3] + f"(?:{m[3:]})?" for m in MONTHS)
FORMS = [
    (re.compile(rf"({NAMED})\.?\s*(\d{{1,2}})(?:st|nd|rd|th)?\s*,?\s*((?:19|20)\d\d)", re.I), "mdy"),
    (re.compile(rf"(\d{{1,2}})(?:st|nd|rd|th)?\s*(?:day\s+)?(?:of\s+)?({NAMED})\.?,?\s*((?:19|20)\d\d)", re.I), "dmy"),
    (re.compile(r"(\d{1,2})/(\d{1,2})/((?:19|20)\d\d)"), "num"),
]


def days(text):
    out = set()
    for form, order in FORMS:
        for a, b, year in form.findall(text):
            if order == "mdy":
                month, day = [m[:3] for m in MONTHS].index(a[:3].lower()) + 1, int(b)
            elif order == "dmy":
                month, day = [m[:3] for m in MONTHS].index(b[:3].lower()) + 1, int(a)
            else:
                month, day = int(a), int(b)
            out.add(f"{year}-{month:02}-{day:02}")
    return out


BEGINS = re.compile(r"(?:commenc\w*|begin\w*|from|start\w*|effective|entered into|dated?|as of|since|period of|means)\W+(?:\w+\W+){0,3}$", re.I)


def closing_days(text):
    out = set()
    for form, _ in FORMS:
        for found in form.finditer(text):
            is_range_start = re.match(r"\W*(?:through|to|until|till|-|–)\W", text[found.end():found.end() + 12])
            if not BEGINS.search(text[:found.start()][-60:]) and not is_range_start:
                out |= days(found.group(0))
    return out


def main():
    archive, program = Path(sys.argv[1]), sys.argv[2]
    with zipfile.ZipFile(archive) as z:
        contracts = json.loads(z.read("CUADv1.json"))["data"]
    asked, wanted = [], {}
    for contract in contracts:
        part = contract["paragraphs"][0]
        asked.append(json.dumps({"id": contract["title"], "text": part["context"]}))
        marked = [a["text"] for q in part["qas"] if q["id"].endswith("Expiration Date") for a in q["answers"]]
        wanted[contract["title"]] = closing_days(" \n ".join(marked))
    done = subprocess.run([program], input="\n".join(asked), capture_output=True, text=True, encoding="utf-8", check=True)
    hit = miss = right = other = 0
    missed, others = [], []
    for line in done.stdout.splitlines():
        row = json.loads(line)
        want = wanted[row["id"]]
        ends = [f for f in row["found"] if f["kind"] in ("ends", "renews")]
        got = {f["day"] for f in ends}
        hit += len(want & got)
        miss += len(want - got)
        missed += [(row["id"][:40], day) for day in sorted(want - got)]
        for found in row["found"]:
            if found["day"] in want:
                right += 1
            else:
                other += 1
                others.append((row["id"][:30], found["kind"], found["day"], found["label"], found["line"]))
    print(json.dumps({"contracts": len(contracts), "with_a_written_expiry_date": sum(1 for w in wanted.values() if w),
                      "marked_dates": hit + miss, "found": hit, "missed": miss, "listed_and_marked": right, "listed_not_marked": other}))
    if len(sys.argv) > 3:
        Path(sys.argv[3]).write_text(json.dumps({"missed": missed, "others": others}, ensure_ascii=False, indent=1), encoding="utf-8")


main()
