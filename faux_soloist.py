#!/usr/bin/env python3
"""Faux Soloist pour les tests : même ligne de commande, mêmes messages.
Règles relevées sur le vrai : `play` ne vaut que sur l'appareil actif, la file
passe avant les recommandations, et une fin de liste enchaîne sur une suggestion."""
import asyncio, json, os, sys, time
import websockets

a = sys.argv[1:]
arg = lambda n: a[a.index(n) + 1]
data = arg("--data-dir")
key = os.path.join(data, "credentials", "api_key")
if a[0] == "setup-api-key":
    k = sys.stdin.readline().strip()
    if not k:
        sys.exit(1)
    os.makedirs(os.path.dirname(key), exist_ok=True)
    open(key, "w").write(k)
    sys.exit(0)
if not os.path.exists(key):
    sys.exit(1)
if open(key).read() == "spak_perimee":
    sys.exit(10)
log = open(os.path.join(data, "recu.txt"), "a")
LENGTH = 3000
paired = os.path.join(data, "associe")
try:
    prefs = dict(l.strip().split("=", 1) for l in open(os.path.join(data, "settings", "prefs")))
except OSError:
    prefs = {}
fade = int(prefs.get("audio.crossfade.time_v2", 0)) if prefs.get("audio.crossfade_v2") == "true" else 0
print("fondu", fade, file=log, flush=True)


async def main():
    st = dict(logged=False, active=False, uri="", at=0.0, pos=0, playing=False, queue=[], auto=0)
    conns = set()

    async def cast(**m):
        for c in list(conns):
            await c.send(json.dumps(m))

    pos = lambda: st["pos"] + (int((time.time() - st["at"]) * 1000) if st["playing"] else 0)
    where = lambda: dict(position_ms=pos(), timestamp_ms=time.time() * 1000, speed=1.0 if st["playing"] else 0.0)

    async def state(s):
        await cast(type="playback_state", status=s, item=dict(uri=st["uri"]), position=where(), is_active=st["active"])

    async def start(uri):
        changed = uri != st["uri"]
        st.update(uri=uri, playing=False, pos=0)
        if changed:
            await cast(type="track_changed", item=dict(uri=uri))
        await state("buffering")
        await asyncio.sleep(0.15)
        st.update(playing=True, at=time.time())
        await cast(type="playback_changed", status="playing")
        await state("playing")
        await cast(type="position_sync", position=where())

    async def clock():
        while True:
            await asyncio.sleep(0.05)
            # Le fondu enchaîné ne vaut que pour la file d'attente.
            if st["playing"] and pos() >= LENGTH - (fade if st["queue"] else 0):
                if st["queue"]:
                    await start(st["queue"].pop(0))
                else:
                    st["auto"] += 1
                    await start(f"spotify:track:suggestion{st['auto']}")

    async def client(ws):
        conns.add(ws)
        await ws.send(json.dumps(dict(type="auth_state", logged_in=st["logged"], is_active=st["active"])))
        async for m in ws:
            m = json.loads(m)
            c = m["command"]
            print(c, m.get("uri", m.get("volume", "")), file=log, flush=True)
            if not st["logged"]:
                await ws.send(json.dumps(dict(type="error", message="command requires authentication")))
                continue
            await ws.send(json.dumps(dict(type="command_result", command=c)))
            if c == "activate":
                st["active"] = True
                await cast(type="device_changed", is_active=True)
            elif not st["active"]:
                continue  # part vers un autre appareil
            elif c == "play" and "uri" in m:
                await start(m["uri"])
            elif c == "play":
                st.update(playing=True, at=time.time())
                await state("playing")
            elif c == "pause":
                st.update(pos=pos(), playing=False)
                await state("paused")
            elif c == "seek":
                st.update(pos=m["position_ms"], at=time.time())
                await cast(type="position_sync", position=where())
            elif c == "add_to_queue":
                st["queue"].insert(0, m["uri"])

    async with websockets.serve(client, "127.0.0.1", 0) as s:
        port = s.sockets[0].getsockname()[1]
        open(os.path.join(data, "ws.port"), "w").write(str(port))
        # Première fois : quelqu'un choisit l'appareil au bout d'une seconde.
        await asyncio.sleep(0.4 if os.path.exists(paired) else 1.2)
        if not os.path.exists(paired):
            print("I zeroconf: received addUser", flush=True)
            missed = os.path.join(data, "rate")
            if not os.path.exists(missed):
                # Le premier choix échoue, et cette instance refuse les suivants.
                open(missed, "w").close()
                print("E Connect session creation failed: session_auth_info_not_found", flush=True)
                await asyncio.sleep(60)
        open(paired, "w").close()
        st["logged"] = True
        await cast(type="auth_state", logged_in=True, is_active=False)
        await clock()


asyncio.run(main())
