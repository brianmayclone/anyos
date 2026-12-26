"""How maps look that Android apps show with the free services.

The data comes from OpenFreeMap (OpenStreetMap in the OpenMapTiles schema),
which needs no key. Letters and symbols are those that microG has with it. The
names in `metadata` let apps change colors and hide parts, as with Google Maps.
"""
import json

# microG adds the key of another service to this address. What follows a # stays
# in the program and is never sent.
TILES = "https://tiles.openfreemap.org/planet#"
CREDIT = ('<a href="https://openfreemap.org">OpenFreeMap</a> <a href="https://www.openmaptiles.org/">&copy; OpenMapTiles</a> '
          'Data from <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>')
NAME = ["coalesce", ["get", "name:latin"], ["get", "name"]]
HALO = {"text-halo-color": "#ffffff", "text-halo-width": 1.2, "text-halo-blur": 0.5}


def zoom(*stops):
    return ["interpolate", ["linear"], ["zoom"], *stops]


def one_of(key, *values):
    return ["match", ["get", key], list(values), True, False]


def layer(id, type, source, feature, element, paint, only=None, layout=None, start=None):
    made = {"id": id, "type": type, "metadata": {"microg:gms-type-feature": feature, "microg:gms-type-element": element}}
    if source:
        made |= {"source": "map", "source-layer": source}
    if start is not None:
        made["minzoom"] = start
    if only:
        made["filter"] = only
    return made | {"layout": layout or {}, "paint": paint}


def area(id, source, feature, color, only=None, start=None):
    return layer(id, "fill", source, feature, "geometry.fill", {"fill-color": color}, only, start=start)


# From the least to the most important: classes, kind, color, border, first level, widths.
ROADS = (
    ("path", ("path", "track"), "road.local", "#ffffff", None, 14, (14, 0.5, 18, 3, 22, 10)),
    ("service", ("service",), "road.local", "#ffffff", "#e3e5e8", 14, (14, 0.5, 16, 3, 22, 24)),
    ("street", ("minor",), "road.local", "#ffffff", "#dcdfe3", 12, (12, 0.7, 16, 6, 22, 40)),
    ("secondary", ("secondary", "tertiary"), "road.local", "#ffffff", "#d3d7dc", 9, (9, 0.5, 13, 3, 16, 10, 22, 56)),
    ("primary", ("primary", "trunk"), "road.highway", "#fff2c2", "#ead9a0", 7, (7, 0.6, 12, 3, 16, 12, 22, 66)),
    ("motorway", ("motorway",), "road.arterial", "#ffe28a", "#e8c465", 5, (5, 0.7, 9, 2, 15.5, 8, 22, 78)),
)
ROUND = {"line-cap": "round", "line-join": "round"}


def roads():
    tunnel, bridge = one_of("brunnel", "tunnel"), one_of("brunnel", "bridge")
    for part, where, faint in (("_tunnel", tunnel, 0.5), ("", ["!", ["any", tunnel, bridge]], 1), ("_bridge", bridge, 1)):
        for border in (True, False):
            for id, classes, feature, color, edge, start, widths in ROADS:
                if border and not edge:
                    continue
                only = ["all", ["==", ["geometry-type"], "LineString"], one_of("class", *classes), where]
                paint = {"line-color": edge if border else color, "line-opacity": faint}
                # The width of a line with a gap is that of each edge.
                paint |= {"line-width": 1, "line-gap-width": zoom(*widths)} if border else {"line-width": zoom(*widths)}
                yield layer(id + part + "_border" * border, "line", "transportation", feature,
                            "geometry.stroke" if border else "geometry.fill", paint, only, dict(ROUND) if not border else None, start)


def words(id, source, feature, color, size, only=None, start=None, font="Roboto Regular", paint=None, **layout):
    settings = {"text-field": NAME, "text-font": [font], "text-size": size, "text-max-width": 8}
    settings |= {key.replace("_", "-"): value for key, value in layout.items()}
    return layer(id, "symbol", source, feature, "labels.text", {"text-color": color, **HALO, **(paint or {})}, only, settings, start)


def places():
    named = ["any", ["has", "name"], ["has", "name:latin"]]
    along = {"symbol_placement": "line", "text_padding": 5}
    yield words("water_name", "water_name", "water", "#5b8fb0", 12, ["all", named, ["==", ["geometry-type"], "Point"]])
    yield words("river_name", "waterway", "water", "#5b8fb0", 11, named, 13, **along)
    yield words("street_name", "transportation_name", "road.local", "#575757", zoom(13, 9, 18, 13),
                one_of("class", "minor", "service", "path", "track"), 14, **along)
    yield words("secondary_name", "transportation_name", "road.local", "#575757", zoom(12, 9, 18, 14),
                one_of("class", "secondary", "tertiary"), 12, **along)
    yield words("primary_name", "transportation_name", "road.highway", "#5d5437", zoom(11, 9, 18, 14),
                one_of("class", "primary", "trunk"), 11, **along)
    shield = ["concat", "shield_", ["match", ["get", "class"], "motorway", "rectangle-blue_", "rectangle-white_"], ["to-string", ["get", "ref_length"]]]
    yield layer("road_number", "symbol", "transportation_name", "road", "labels.icon",
                {"text-color": ["match", ["get", "class"], "motorway", "#ffffff", "#333333"]},
                ["all", ["has", "ref"], [">=", ["get", "ref_length"], 2], ["<=", ["get", "ref_length"], 6],
                 one_of("class", "motorway", "trunk", "primary")],
                {"icon-image": shield, "icon-size": 0.75, "text-field": ["get", "ref"], "text-font": ["Roboto Medium"], "text-size": 9,
                 "text-offset": [0, 0.1], "symbol-placement": ["step", ["zoom"], "point", 11, "line"], "symbol-spacing": 400,
                 "icon-rotation-alignment": "viewport", "text-rotation-alignment": "viewport"}, 7)
    symbol = ["match", ["get", "class"],
              ["museum", "lodging", "theatre", "grocery", "restaurant"], ["concat", "poi_", ["get", "class"]],
              ["fast_food"], "poi_restaurant", ["cafe", "bar", "beer", "bakery"], "poi_generic_orange",
              ["park", "garden", "golf", "campsite", "zoo", "stadium", "pitch", "cemetery"], "poi_generic_green",
              ["bank", "parking"], "poi_generic_purple", ["hospital", "doctors", "pharmacy"], "poi_generic_red",
              ["shop", "clothing_store", "alcohol_shop"], "poi_generic_blue",
              ["attraction", "castle", "art_gallery", "cinema", "music", "monument"], "poi_generic_teal", "poi_generic"]
    for id, start, only in (("poi_important", 14, ["<=", ["get", "rank"], 6]), ("poi", 16, ["all", [">", ["get", "rank"], 6], ["<=", ["get", "rank"], 30]]),
                            ("poi_all", 18, [">", ["get", "rank"], 30])):
        yield words(id, "poi", "poi", "#4f5b66", 12, ["all", named, only], start, icon_image=symbol, icon_size=0.5,
                    text_anchor="top", text_offset=[0, 0.9], text_optional=True)
    yield words("airport_name", "aerodrome_label", "transit.station.airport", "#4c6785", 12, named, 10)
    yield words("suburb_name", "place", "administrative.neighborhood", "#7a7f85", zoom(11, 10, 16, 14),
                one_of("class", "suburb", "quarter", "neighbourhood", "hamlet", "isolated_dwelling"), 11)
    yield words("village_name", "place", "administrative.locality", "#4a4d50", zoom(9, 10, 15, 16), one_of("class", "village"), 9)
    yield words("town_name", "place", "administrative.locality", "#3b3e41", zoom(6, 10, 14, 18), one_of("class", "town"), 6)
    yield words("province_name", "place", "administrative.province", "#8a8f95", zoom(4, 9, 8, 14), one_of("class", "state", "province"), 4,
                text_transform="uppercase", text_letter_spacing=0.1) | {"maxzoom": 8}
    yield words("city_name", "place", "administrative.locality", "#2b2d30", zoom(4, 11, 7, 14, 13, 22), one_of("class", "city"), 4, "Roboto Medium",
                symbol_sort_key=["get", "rank"], icon_image=["step", ["zoom"], ["case", ["==", ["get", "capital"], 2], "capital", "city"], 8, ""],
                icon_size=0.5, text_anchor=["step", ["zoom"], "bottom", 8, "center"], text_offset=["step", ["zoom"], ["literal", [0, -0.2]], 8, ["literal", [0, 0]]])
    yield words("country_name", "place", "administrative.country", "#3c4043", zoom(1, 10, 6, 18), one_of("class", "country"), 1, "Roboto Medium",
                symbol_sort_key=["get", "rank"]) | {"maxzoom": 9}


def style():
    border = lambda level: ["all", ["==", ["get", "admin_level"], level], ["!=", ["get", "maritime"], 1]]
    layers = [
        layer("background", "background", None, "landscape.natural.landcover", "geometry.fill",
              {"background-color": zoom(4, "#ece9e0", 8, "#f5f5f5", 16, "#f3f3f3")}),
        area("grass", "landcover", "landscape.natural.landcover", "#dcefd2", one_of("class", "grass", "farmland", "wetland")),
        area("forest", "landcover", "landscape.natural.landcover", "#c5e5bb", one_of("class", "wood")),
        area("sand", "landcover", "landscape.natural.landcover", "#f6eed3", one_of("class", "sand")),
        area("snow", "landcover", "landscape.natural.landcover", "#ffffff", one_of("class", "ice")),
        area("landuse", "landuse", "landscape.man_made", "#eceef1", one_of("class", "commercial", "industrial", "retail", "railway"), 10),
        area("public", "landuse", "poi", "#f1ece6", one_of("class", "school", "university", "college", "hospital"), 12),
        area("park", "park", "poi.park", "#cdebc0"),
        area("pitch", "landuse", "landscape.natural.terrain", "#bfe5b0", one_of("class", "pitch", "stadium", "cemetery", "playground"), 13),
        area("water", "water", "water", "#a9d5ee", ["!=", ["get", "brunnel"], "tunnel"]),
        layer("river", "line", "waterway", "water", "geometry.fill", {"line-color": "#a9d5ee", "line-width": zoom(8, 0.5, 14, 2, 20, 10)},
              ["!=", ["get", "brunnel"], "tunnel"], dict(ROUND), 8),
        layer("aeroway", "line", "aeroway", "transit.station.airport", "geometry.fill",
              {"line-color": "#dfe3e8", "line-width": ["interpolate", ["exponential", 1.5], ["zoom"], 11, ["match", ["get", "class"], "runway", 3, 1], 18, ["match", ["get", "class"], "runway", 60, 18]]},
              ["==", ["geometry-type"], "LineString"], None, 11),
        area("building", "building", "landscape.man_made", "#e6e8eb", None, 14),
        layer("building_border", "line", "building", "landscape.man_made", "geometry.stroke", {"line-color": "#d5d8dc", "line-width": 0.6}, None, None, 15),
        *roads(),
        layer("railway", "line", "transportation", "transit.line", "geometry.fill", {"line-color": "#c3c7cc", "line-width": zoom(11, 0.6, 16, 2)},
              one_of("class", "rail", "transit"), None, 11),
        layer("building_3d", "fill-extrusion", "building", "landscape.man_made", "geometry.fill",
              {"fill-extrusion-color": "#e6e8eb", "fill-extrusion-opacity": 0.4,
               "fill-extrusion-height": zoom(15, 0, 16, ["coalesce", ["get", "render_height"], 0]),
               "fill-extrusion-base": zoom(15, 0, 16, ["coalesce", ["get", "render_min_height"], 0])},
              ["!=", ["get", "hide_3d"], True], None, 15),
        layer("province", "line", "boundary", "administrative.province", "geometry.stroke",
              {"line-color": "#b9bec4", "line-width": 1, "line-dasharray": [3, 2]}, border(4), None, 4),
        layer("country", "line", "boundary", "administrative.country", "geometry.stroke",
              {"line-color": "#8d949b", "line-width": zoom(2, 0.7, 8, 1.8)}, border(2)),
        *places(),
    ]
    return {"version": 8, "name": "anyOS", "sources": {"map": {"type": "vector", "url": TILES, "attribution": CREDIT}},
            "sprite": "asset://sprites", "glyphs": "asset://{fontstack}/{range}.pbf", "layers": layers}


def text():
    return json.dumps(style(), separators=(",", ":"), ensure_ascii=False).encode()
