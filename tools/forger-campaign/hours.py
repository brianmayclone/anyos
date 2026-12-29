#!/usr/bin/env python3
"""Reckon the playing time of the campaign and write its tables.

The seconds for one piece are what tests/graphics/forger_way.rs measures with
the rules of the game (test prices_of_work): digging in the real land, making,
and the hands at the laboratory. Nothing here counts waiting for flasks,
machines or concrete.

    python3 tools/forger-campaign/hours.py            # sums
    python3 tools/forger-campaign/hours.py --tables   # tables for the document
"""
import sys

# Seconds for one piece, measured.
# A sack is reckoned from its sand, hay and making, not measured.
MAKE = dict(rail=0.83, brick=1.28, plank=0.61, glass=3.70, concrete=5.19, cable=1.97, pole=7.65,
            iron=11.58, gold=31.80, diamond=46.50, pitch=37.50, station=190.5, loco=131.4,
            hopper=65.5, turbine=229.5, core=642.8, vessel=165.2,
            sack=1.6, stone=0.78, coal=7.6, ore=10.3, wood=1.45, food=20.0)
PUT = 1.2       # seconds to lay a block with a look at it
DIG = 0.5       # a block of rock with a pickaxe
WALK = 4.3 / 1.4  # metres a second on foot, with detours
RIDE = 10.0     # metres a second by train, with slopes and stops

def h(seconds): return seconds / 3600.0
def build(**n): return h(sum(k * (MAKE[i] + PUT) for i, k in n.items()))
def bring(**n): return h(sum(k * MAKE[i] for i, k in n.items()))
def dig(n): return h(n * (DIG + 0.25))
def walk(km): return h(km * 1000 / WALK)
RIDDEN = []
def ride(km):
    RIDDEN.append(km)
    return h(km * 1000 / RIDE)
def talk(n): return h(n * 90)
def plan(minutes): return h(minutes * 60)

HOP = 3.1       # kilometres from stop to stop; the land of the campaign has a village at each
def house(n): return build(brick=55 * n, plank=140 * n, stone=70 * n, wood=20 * n, glass=16 * n) + plan(6 * n)
def rails(km): return build(rail=1000 * km) + walk(km)          # by hand
def wagon(km): return bring(rail=1000 * km) + h(km * 1000 / 2)  # with the track wagon
def bed(km, blocks): return h(km * 1000 * blocks * 1.1)         # cuttings and banks, dug and filled
def line(km): return build(pole=1000 * km / 20) + walk(km)
def bridge(m): return build(stone=26 * m)
def tunnel(m): return dig(15 * m) + build(stone=2 * m, plank=2 * m)

# Reckoned hours and estimated hours (search, fights, thinking, looking).
MAIN = [
 ("1", "Endstation", [
  ("Der letzte Zug", "Werkbank und zwei Fackeln aufstellen", build(plank=8) + walk(0.1), 0.1),
  ("Eine Lok ohne Gleise", "Jorin 12 Eisenerz und 16 Kohle bringen", bring(ore=12, coal=16) + walk(0.2) + talk(1), 0.25),
  ("Holz und Brot", "64 Stämme fällen und 12 Brote am Feuer backen", bring(wood=64, food=12) + walk(0.4) + talk(1), 0.3),
  ("Unter Tage", "25 m tief graben, sechs Leitern und zwei Fackeln setzen", dig(50) + build(plank=8) + walk(0.1), 0.2),
  ("ENTSCHEIDUNG 1", "40 Kohle und danach 8 Eisen oder 48 Ziegel und 12 Glas", bring(coal=40) + min(bring(iron=8), bring(brick=48, glass=12)) + walk(0.2) + talk(2), 0.2)]),
 ("2", "Stille Gleise", [
  ("Spuren im Gras", "Der Trasse zu Fuß nach Osten folgen, zwei Dörfer finden", walk(2 * HOP) + talk(8), 1.5),
  ("ENTSCHEIDUNG 2", "Alte Schienen zurückfordern, abkaufen oder neue schmieden", min(bring(plank=384), bring(gold=12, food=12), bring(rail=384)) + talk(16) + walk(3), 1.0),
  ("Die ersten drei Kilometer", "Gleis bis ins zweite Dorf, von Hand", rails(HOP), 0.5),
  ("Der gebrochene Viadukt", "Zwei Bögen und ein verschütteter Tunnel", bridge(70) + tunnel(60) + plan(30), 1.0),
  ("Der Gleisbauwagen", "Wagen bauen, der Schienen selbst verlegt; braucht Dampf und Räder", bring(iron=24, cable=16, ore=8, plank=12) + talk(4), 1.0),
  ("Bis zur Mühle", "Gleis zu zwei weiteren Dörfern", wagon(2 * HOP) + bridge(60) + ride(12), 0.6),
  ("Fahrplan", "Zwei Bahnhöfe, Verladerampen, Wasser und Kohle an der Strecke", 2 * build(brick=700, plank=600, stone=500, glass=60) + bring(coal=400, hopper=4) + ride(18), 1.0)]),
 ("3", "Was ein Dorf wert ist", [
  ("Das fünfte Dorf", "Gleis zum vierten Halt", wagon(HOP) + ride(2 * HOP), 0.3),
  ("Ware gegen Ware", "Acht Lieferungen in vier Dörfer", ride(8 * HOP) + bring(coal=120, brick=96, plank=144, glass=12, rail=64, food=12, iron=6), 1.2),
  ("Zwei Dörfer, eine Quelle", "Stoßheber am Fluss, Rohre und Brunnen für zwei Dörfer", bring(ore=60) + h(300 * PUT) + ride(6 * HOP) + plan(20), 1.0),
  ("ENTSCHEIDUNG 3", "Wem gehört die Bahn: allen, dem Händler Kasper, dir allein; danach je Weg eine Aufgabe", talk(4) + ride(8 * HOP) + bring(food=32), 0.5),
  ("Neue Häuser", "Acht Häuser für Rückkehrer, mit Tür, Bett und Licht", house(8), 1.2),
  ("Runas Labor", "Alle dreizehn Stoffe herstellen", bring(iron=20, gold=5) + h(60 * 45), 1.5),
  ("Hausbesuche", "Seife und Salz für vier Dörfer", ride(8 * HOP) + h(48 * 15), 0.3),
  ("Das Barometer fällt", "Stämme für drei Dörfer", ride(8 * HOP) + bring(wood=72), 0.3),
  ("Sturmnacht", "Abstützen, den Sturm überstehen, danach je Weg aufbauen", plan(11) + bring(plank=160, brick=43, glass=4, gold=6), 0.8)]),
 ("4", "Das erste Licht", [
  ("Strom für die Schmiede", "Zwei Wasserräder, Kabel, Schalter und vier Lampen", build(cable=60) + bring(ore=4, wood=4, plank=20, glass=4) + walk(1) + plan(15), 0.6),
  ("ENTSCHEIDUNG 4", "Acht Wasserräder am Fluss oder ein Kohlekraftwerk mit vier Generatoren", build(cable=120) + bring(ore=16, wood=16, plank=80) + talk(4) + walk(2) + plan(20), 0.8),
  ("Fünf Dörfer am Netz", "Masten entlang der Bahn, fünf Anschlüsse", line(4 * HOP) + bring(station=5, ore=28, wood=28, plank=140) + build(cable=250) + ride(20), 1.0),
  ("Wer hat das Licht genommen?", "Lücke in der Leitung finden, nachts wachen, Verfolgung, Levin anhören", walk(6) + bring(food=24, coal=40) + ride(12) + talk(6), 1.2),
  ("Förderband und Aufzug", "Aufzug und zwölf Bänder unter Strom, 45 m tief", dig(1200) + build(plank=120, cable=90) + bring(ore=30) + plan(15), 0.8)]),
 ("5", "Die Nordbahn", [
  ("Die alte Karte", "Fünf Orte aus Truhenkarten finden, Türme und Tempel", walk(14) + ride(25), 4.0),
  ("Vermessung", "Beide Trassen ablaufen, Pfähle setzen", walk(14) + build(plank=300), 1.0),
  ("ENTSCHEIDUNG 5", "Durch den Berg oder am Wasser entlang: eigene Strecke, 6 km",
   wagon(6.1) + bed(6.1, 3.2) + min(tunnel(900) + bridge(80), bridge(420) + tunnel(60)) + plan(90), 3.0),
  ("Zwei Bahnhöfe im Norden", "Bahnhof, Lager, Lokschuppen", 2 * build(brick=900, plank=800, stone=700, glass=80), 1.0),
  ("Das Werk im Nebel", "Die Ruine der Gesellschaft: Schutzanzug, Zähler, Tagebücher", bring(iron=20, gold=6, glass=20) + walk(4) + dig(900), 3.0),
  ("ENTSCHEIDUNG 6", "Die Wahrheit über die Gleise: allen sagen, nur dem Rat, niemandem", talk(24) + ride(45) + bring(wood=80, food=24), 1.5)]),
 ("6", "Der glühende Stein", [
  ("Tief unten", "Mine auf 60 m, Leuchtgestein für zwei Kerne, Blei fehlt: Beton", dig(5200) + bring(pitch=70) + build(plank=700, concrete=200), 2.0),
  ("Beton", "Kalkofen, Tongrube, Mischplatz am Fluss", build(brick=600, stone=500) + bring(iron=30) + dig(1200), 1.0),
  ("ENTSCHEIDUNG 7", "Eigener Reaktor, alten Standort sichern oder ganz ohne Kernkraft",
   min(build(concrete=1250, cable=120) + bring(core=1, turbine=4, pitch=16, gold=14, iron=60),
       build(concrete=1100) + bring(iron=40, gold=4) + walk(6)), 3.0),
  ("Zehn Dörfer", "Netz nach Norden, fünf weitere Anschlüsse", line(6.1 + 2 * HOP) + bring(station=5) + ride(40), 1.0),
  ("Das Leck", "Acht Stellen mit dem Zähler finden, ausgraben, mit Beton füllen, Leitung für Trinkwasser", dig(700) + build(concrete=144) + bring(iron=120) + walk(6) + ride(12), 2.5)]),
 ("7", "Hochwasser", [
  ("Der lange Regen", "Dämme um die unteren Häuser von drei Dörfern, zwei Reihen Sandsäcke oder Stein, dazu Brot", build(sack=750) + ride(6 * HOP) + bring(food=45) + walk(4), 1.0),
  ("ENTSCHEIDUNG 8", "Die Nacht am Damm: das Werk halten oder die untere Stadt", h(680) + ride(HOP), 0.8),
  ("Nach der Flut", "Je nach Entscheidung sechs Häuser am Fluss oder der gerissene Mast und Kabel; dazu die Brücke mit ihrem Gleis", house(3) + bridge(18) + rails(0.05) + ride(8 * HOP), 1.2),
  ("Vom Dorf zur Stadt", "Zwei Dörfer bekommen zusammen 24 Häuser; die Bewohner bauen, du lieferst", bring(brick=512, plank=768, glass=64) + ride(10 * HOP), 1.0)]),
 ("8", "Eine Sonne im Ring", [
  ("Alles, was man wissen muss", "Magnete, Kälte, Plasma, schweres Wasser, Fusion", bring(gold=230, iron=190, diamond=95, glass=140) + h(120 * 40), 1.5),
  ("Der Platz am See", "Ebener Boden aus Beton am Wasser, darauf das Herz", dig(2500) + build(concrete=625) + plan(60), 1.0),
  ("Sechzehn Kammern", "Kammern, Spulen, Kühler, Pumpen", bring(vessel=16) + bring(cable=500, gold=90, iron=300, diamond=32), 1.2),
  ("Der erste Anstoß", "Heizer, Turbinen, schweres Wasser und Generatoren für den Start", bring(turbine=7, cable=600, gold=40, iron=260, ore=170, coal=520) + ride(30) + build(cable=200), 1.0),
  ("ENTSCHEIDUNG 9", "Zünden, 3000 Kilowatt halten, und wem das Licht gehört", talk(20) + ride(30), 1.5),
  ("Was die Antwort verlangt", "Lampen für drei Dörfer, Zähler für Kasper oder ein Turm am See", bring(cable=120, iron=20, glass=32) + ride(3 * HOP), 0.6),
  ("Licht für das ganze Land", "Zwei Städte und zehn Dörfer am Ring, dann die Heimfahrt", line(4 * HOP) + bring(station=6) + build(cable=600) + ride(60), 1.5)]),
]

# Tasks that are in the game, with the amounts they really ask for.
SIDE = [
 ("Die Blätter aus der Schublade", "Zwölf Blätter in alten Türmen und Tempeln, nach Karten", walk(8), 2.5),
 ("Der Hof am Hang", "Hof einzäunen, sechs Tiere mit Futter gewinnen", build(plank=60) + walk(2), 1.0),
 ("Wolle für den Winter", "30 Wolle, 16 Milch, 20 Eier von eigenen Tieren", h(66 * 20), 1.0),
 ("Der große Fisch", "Fische angeln und bringen", h(0), 0.7),
 ("Salz und Seife", "Erste Seife und Salz für Runa", h(10 * 45), 0.3),
 ("Jorin will aufs Wasser", "Floß oder Schiff bauen, drei Kilometer fahren", build(plank=80) + h(3000 / 5), 0.7),
 ("Unter dem See", "Taucheranzug, sechs Meter tief, Ton heben", bring(iron=8, glass=4) + dig(40) + walk(2), 0.7),
 ("Drei Fenster", "90 Scheiben Glas in drei Farben", bring(glass=90) + h(9 * 45), 0.5),
 ("Die Kinder von Eikdal", "Schule mit Regalen, Tischen, Stühlen und Licht", build(plank=300, brick=150, glass=12), 0.5),
 ("Hausbesuche mit dem Zug", "Seife in acht Dörfer entlang der Strecke", ride(16 * HOP) + h(24 * 15), 0.3),
 ("Drei Tempel", "Drei Tempel nach Karten finden und erkunden", walk(3), 1.0),
 ("Mäntel für den Norden", "Zwölf Häute und zwanzig Federn von der Jagd", walk(4), 1.2),
 ("Licht unter dem Berg", "Stollen auf 45 m, abgestützt, sechs Lampen mit Strom", dig(700) + build(wood=24, cable=60), 0.5),
 ("Den Sternen näher", "Sternwarte auf einem Gipfel, Lampen mit Strom", build(brick=120, glass=40, cable=40) + walk(6), 1.0),
 ("Die Halle der Maschinen", "Sechs Maschinenarten laufen unter einem Dach", build(brick=150, glass=40, cable=80) + bring(iron=20), 1.2),
 ("Eimer für Eikdal und der Waldbrand", "Acht Eimer bauen, bei Trockenheit 40 Flammen am Wasser löschen", bring(plank=32) + walk(3), 0.9),
 ("Klopfen im Berg", "Drei Einbrüche einer Mine freigraben und abstützen, drei Leute hinauslassen", dig(350) + build(wood=12) + walk(2), 0.7),
 ("Kaspers Schulden", "Ihm Gold bringen und entscheiden; vier Ladungen Salz nachts an Wachen vorbei oder drei Dörfern Bescheid sagen", ride(20) + walk(5) + talk(6), 0.7),
 ("Der letzte Lokführer", "Eine verschüttete Lok ausgraben, reparieren, über eigene Schienen heimfahren und einen Rekord schlagen", dig(130) + bring(iron=54, glass=6, cable=12) + rails(0.06) + ride(28), 1.0),
 ("Ein Helfer mit Ehrgeiz", "Ein Haus vormachen, den Helfer bis zur dritten Stufe üben lassen, drei Häuser in einer Straße, dann entscheiden", house(1) + bring(brick=400, plank=350, glass=30) + ride(4 * HOP), 0.8),
 ("Der Wegweiser", "Nebenstrecke zu einem Dorf ohne Zug, mindestens 1,4 km, dann 192 Kohle dorthin", wagon(1.8) + bed(1.8, 2.5) + bridge(30) + bring(coal=192, hopper=2) + ride(12), 1.2),
 ("Der Postbote mit dem Fahrrad", "Vier pünktliche Runden mit Briefen für jeden Halt über vier Abschnitte", ride(4 * 4 * HOP) + h(4 * 4 * 25), 0.4),
 ("Sommer hinter Glas", "Geschlossenes Gewächshaus mit Glasdach und Wasser, darin sechzig Ähren", build(glass=100, brick=60) + plan(10), 0.6),
 ("Der lange Tisch", "Brot, gebratener Fisch, Milch, Eier und Weizen für ein Fest", h(24 * 40), 0.8),
 ("Die Wölfe des Nordens", "Fünf Orte einer Fährte finden, entscheiden; Wölfe jagen, drei Nächte Schafe hüten oder sie mit Fleisch wegführen", walk(3) + build(wood=24, plank=30), 0.6),
 ("Der große Schornstein", "Kohlekraftwerk mit 300 kW: Kessel, gemauerter Schornstein, Turbinen, Wasser", build(brick=210, stone=40, turbine=2, cable=30, iron=40) + bring(coal=64) + plan(10), 0.6),
 ("Kohle von allein", "Förderband oder Güterwagen bringt 96 Kohle zum Kessel", build(iron=24, plank=24, cable=12) + bring(coal=96, hopper=1), 0.4),
 ("Das tiefe Flöz", "Schacht mit Aufzug auf 60 m, vierzig Stämme, acht Lampen, 160 Kohle", dig(3200) + build(wood=40, plank=60, iron=12, cable=80, glass=8) + bring(coal=160) + walk(1), 0.8),
 ("Das Licht am Kap", "Leuchtturm am Wasser mit Lampe unter Strom", build(brick=190, stone=60, glass=16, cable=30) + walk(1.5) + plan(12), 0.4),
 ("Heim bei Nacht", "Vom Leuchtturm 600 m hinaus und im Dunkeln zurück", h(1200 / 4.0) + plan(5), 0.3),
 ("Ein Loch im See", "Im Winter acht Fische durch das Eis angeln", h(8 * 50) + walk(0.6), 0.2),
 ("Die Winterstraße", "1500 m über Eis, dann Brot und Wolle für Levin", walk(1.5 * 1.4) + bring(food=24) + h(12 * 15), 0.2),
 ("Die dunklen Wochen", "Zwei Kessel an einer Leitung, 600 kW, Licht in fünf Dörfern, Kohle in drei davon", build(brick=250, stone=40, turbine=2, cable=40, iron=40) + bring(coal=320) + ride(4 * HOP) + plan(10), 0.6),
 ("Weiß und leise", "Fahrdraht über drei Kilometer, Umspannwerk, Triebkopf und Wagen, 120 km/h", bring(iron=235, cable=410, glass=53, gold=8) + h(3.1 * 1000 / 2) + plan(10), 0.5),
 ("Bevor der Kaffee kalt ist", "Mit Triebkopf und Wagen in vier Minuten zum nächsten Halt", ride(3 * HOP), 0.3),
]

# Tasks that are planned and not in the game yet.
PLANNED = [
]

def total(rows): return sum(r[2] for r in rows), sum(r[3] for r in rows)

def main():
    tables = "--tables" in sys.argv
    a = b = 0.0
    for number, name, rows in MAIN:
        r, e = total(rows); a += r; b += e
        if tables:
            print(f"\n### Kapitel {number}: {name} ({r + e:.0f} h)\n\n| Aufgabe | Was zu tun ist | gerechnet | geschätzt |\n|---|---|---:|---:|")
            for q in rows: print(f"| {q[0]} | {q[1]} | {q[2]:.1f} h | {q[3]:.1f} h |")
        else: print(f"{number} {name:26} {r:6.1f} + {e:5.1f} = {r + e:6.1f}")
    for title, side in (("Nebenaufgaben im Spiel", SIDE), ("Geplante Nebenaufgaben", PLANNED)):
        r, e = total(side)
        if tables:
            print(f"\n### {title} ({r + e:.0f} h)\n\n| Aufgabe | Was zu tun ist | gerechnet | geschätzt |\n|---|---|---:|---:|")
            for q in side: print(f"| {q[0]} | {q[1]} | {q[2]:.1f} h | {q[3]:.1f} h |")
    (r, e), (pr, pe) = total(SIDE), total(PLANNED)
    print(f"\nHauptgeschichte {a:.0f} h gerechnet + {b:.0f} h geschätzt = {a + b:.0f} h")
    print(f"Nebenaufgaben   {r:.0f} h gerechnet + {e:.0f} h geschätzt = {r + e:.0f} h")
    print(f"Zusammen        {a + r:.0f} h gerechnet + {b + e:.0f} h geschätzt = {a + b + r + e:.0f} h")
    print(f"Noch geplant    {pr:.0f} h gerechnet + {pe:.0f} h geschätzt = {pr + pe:.0f} h, nicht mitgezählt")
    print(f"Davon Bahnfahrt {sum(RIDDEN):.0f} km = {h(sum(RIDDEN) * 1000 / RIDE):.0f} h")
    print(f"Vorsichtig, Schätzungen halbiert: {a + r + (b + e) / 2:.0f} h, nur Hauptgeschichte {a + b / 2:.0f} h")

main()
