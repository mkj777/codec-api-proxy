"""Asks two proxies the same real questions and shows where the answers differ: compare.py <new> [live]"""

import json
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from urllib import error, request
from urllib.parse import quote

NEW = sys.argv[1]
LIVE = sys.argv[2] if len(sys.argv) > 2 else "https://api.codeclibrary.dev"

QUESTIONS = [
    *(("GET", f"/api/rawg/search?term={quote(title)}") for title in ["Hades", "Baldur's Gate 3", "Ragnarök Online", "NieR:Automata & Co"]),
    *(("GET", f"/api/rawg/details?id={game}") for game in ["274755", "hades-2018", "99999999", ""]),
    *(("GET", f"/api/griddb/search?term={quote(title, safe='')}") for title in ["Hades", "S.T.A.L.K.E.R. 2", "a/b"]),
    *(("GET", f"/api/griddb/{kind}?id=4997889") for kind in ["game", "grids", "heroes", "logos", "icons"]),
    ("GET", "/api/igdb?id=113112"),
    ("GET", "/api/igdb?term=Hades&limit=3"),
    ("POST", "/api/igdb", '{"query":"fields name,slug; where id = (1942,113112); sort id asc;"}'),
    ("POST", "/api/igdb/external_games", 'fields game,uid; where uid = ("1145360","1091500") & external_game_source = 1; sort id asc;'),
    ("POST", "/api/igdb/multiquery", 'query games "one" { fields name; where id = 1942; }; query games "two" { fields name; where id = 113112; };'),
    ("POST", "/api/igdb/games", "fields nonsense"),
    *(("GET", f"/api/hltb/search?term={quote(title)}") for title in ["Hades", "Elden Ring"]),
    ("GET", "/api/art"),
    ("GET", "/nowhere"),
]


def ask(host, method, path, body=None):
    began = time.time()
    try:
        with request.urlopen(request.Request(host + path, body and body.encode(), {"Content-Type": "text/plain"}, method=method), timeout=40) as answer:
            status, text = answer.status, answer.read()
    except error.HTTPError as refusal:
        status, text = refusal.code, refusal.read()
    return status, read(text), round((time.time() - began) * 1000)


def read(text):
    try:
        return json.loads(text)
    except ValueError:
        return text.decode(errors="replace")


different = 0
for question in QUESTIONS:
    with ThreadPoolExecutor() as both:
        live, new = both.map(lambda host: ask(host, *question), [LIVE, NEW])
    is_same = live[:2] == new[:2]
    different += not is_same
    print(f"{'same     ' if is_same else 'DIFFERENT'} {live[0]} {new[0]}  {live[2]:>5} ms {new[2]:>5} ms  {question[0]} {question[1]}")
    if not is_same:
        print(f"  live {json.dumps(live[1])[:200]}\n  new  {json.dumps(new[1])[:200]}")
print(f"{len(QUESTIONS) - different} of {len(QUESTIONS)} answers are the same.")
