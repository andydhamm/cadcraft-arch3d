#!/usr/bin/env python3
# Dormers on arched, curved and flat roofs (phase 40, item B5). A dormer stands on a
# smooth (arched or curved) profile piece by piece, and on a flat deck as a small
# house of its own with four walls. The bent-roof replies of B4 stay equal, and
# their digests and export bytes are checked first (a slope of a dormer is
# one slab as high as the others, closed on the main roof where that is bent).
import hashlib, json, math, os, tempfile
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p40lib.inc')).read())

TMP = tempfile.mkdtemp(prefix='p40-b5-')
os.environ['CADCRAFT_LIBRARY_USER_DIR'] = os.path.join(TMP, 'library')
os.environ['SOURCE_DATE_EPOCH'] = '1793556000'   # 2026-11-01T18:00:00: exports are byte-stable

BENT_BASELINE = {'gambrel/arched': {'digest': '193012df6e486703', 'dxf': 'de1e61e6a85fe30b8f3d97eacaf2e59f51d117969955e6f4a5fc82aef55e5c30', 'exports': {'glb': 'a1b8a6b13f0e2f1c00b91cc485a3e97cc107f4bddbe39a8f65e4ec8b0f49f96c', 'ifc': '3d6f04c16de78a6da1587c8dfe40453a8aaaa5e129b6363fdec17441f1e063b4', 'svg': 'c821fb3acb937803359cdd725f2e709b4460117d17b220359ac2e48d0ff29d21'}, 'reply': {'at': [5.0, 0.6], 'built': True, 'handle': 'a00a0000', 'hole': [[3.95, 0.9169397989875155], [4.0, 0.9599999999999997], [4.0, 0.6], [6.0, 0.6], [6.0, 0.9599999999999997], [6.05, 0.9169397989875155], [6.05, 1.1501778747813274], [6.0, 1.1932380757938117], [5.933299078285998, 1.2421599323699515], [5.893697330901596, 1.2666666666666666], [5.859969671204553, 1.326300023362656], [5.780532579550554, 1.4449076654950441], [5.695551982172898, 1.551627975920371], [5.605631429058226, 1.6457030046604184], [5.511409554792622, 1.7264646111737925], [5.41355554284513, 1.7933392096298868], [5.312764372886717, 1.8458518426354762], [5.209751884899204, 1.8836295544815287], [5.10524969512992, 1.9064040399526907], [5.0, 1.9140135498870814], [4.89475030487008, 1.9064040399526907], [4.790248115100796, 1.8836295544815287], [4.687235627113283, 1.8458518426354762], [4.58644445715487, 1.7933392096298868], [4.488590445207378, 1.7264646111737925], [4.394368570941775, 1.6457030046604184], [4.304448017827102, 1.551627975920371], [4.219467420449446, 1.4449076654950441], [4.140030328795447, 1.326300023362656], [4.106302669098403, 1.2666666666666666], [4.066700921714002, 1.2421599323699515], [4.0, 1.1932380757938117], [3.95, 1.1501778747813274]], 'id': 'dm0', 'kind': 'arched', 'level': 0, 'overhang': 0.05, 'rise': 0.5, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.9}}, 'gambrel/eyebrow': {'digest': '228d85dab8f4556b', 'dxf': '83cb96f6be5afe44bd4c2638d82d9337e4a8d142406cb6d2cc2d66ebe3eea3c0', 'exports': {'glb': '51db85ef93f56c0016d2ead403dab7327d392e427d632a87a12975d19488e113', 'ifc': '47c21a90c000521f4f179044337a56bb671655c83e76ab3c597c4ed173e0d736', 'svg': '7095fcb586626ad2957e0326453384462b18f17c47c1afe81fc2858450de500a'}, 'reply': {'at': [5.0, 0.6], 'built': True, 'handle': 'a00a0000', 'hole': [[3.2, 0.44999999999999996], [3.3499999999999996, 0.44999999999999996], [3.5, 0.44999999999999996], [3.65, 0.44999999999999996], [3.661150733963213, 0.45], [3.8, 0.5017619242061881], [3.95, 0.5668807820285074], [4.021090462189248, 0.6], [4.1, 0.6], [4.25, 0.6], [4.4, 0.6], [4.55, 0.6], [4.7, 0.6], [4.85, 0.6], [5.0, 0.6], [5.15, 0.6], [5.3, 0.6], [5.45, 0.6], [5.6, 0.6], [5.75, 0.6], [5.9, 0.6], [5.978909537810751, 0.6], [6.05, 0.5668807820285069], [6.2, 0.5017619242061876], [6.338849266036785, 0.45], [6.35, 0.44999999999999996], [6.5, 0.44999999999999996], [6.65, 0.44999999999999996], [6.8, 0.44999999999999996], [6.8, 0.6000000000000002], [6.65, 0.6092000269019519], [6.5, 0.6361731409782013], [6.35, 0.6790811690796318], [6.2, 0.7349999999999994], [6.05, 0.8001188578223188], [5.9, 0.8699999999999998], [5.75, 0.9398811421776807], [5.6, 1.0050000000000001], [5.45, 1.0609188309203677], [5.3, 1.1038268590217983], [5.201335606572047, 1.1215687652831061], [5.15, 1.130799973098048], [5.0, 1.1399999999999997], [4.85, 1.130799973098048], [4.798664393427954, 1.1215687652831061], [4.7, 1.1038268590217983], [4.55, 1.0609188309203677], [4.4, 1.0050000000000001], [4.25, 0.9398811421776807], [4.1, 0.8699999999999998], [3.95, 0.8001188578223193], [3.8, 0.735], [3.65, 0.6790811690796323], [3.5, 0.6361731409782019], [3.3499999999999996, 0.6092000269019519], [3.2, 0.6000000000000002]], 'id': 'dm0', 'kind': 'eyebrow', 'level': 0, 'overhang': 0.15, 'rise': 0.9, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 3.6, 'windowHeight': 0.3, 'windowWidth': 0.8}}, 'gambrel/gable': {'digest': '14f1ea9d933fc789', 'dxf': '9bca5662ed4ea0b5fdefffaa1f4f8713863375c7321d337c5ca26279c45dba75', 'exports': {'glb': '92d7006bc330c9eeb5020f0d8921d796ea0305510d8ec261204f50cb0e5462e3', 'ifc': '97133c854b76a40eba3e2e16fe58b1ebb84571702d6cab37adaf4e977de3ba36', 'svg': 'bb1f966bbcbd76358cbc774666c8d62ee7cc0b55e617f7a1e384007fef8e314a'}, 'reply': {'at': [5.0, 0.6], 'built': True, 'handle': 'a00a0000', 'hole': [[3.8, 0.8999999999999999], [4.0, 0.9599999999999997], [4.0, 0.6], [6.0, 0.6], [6.0, 0.9599999999999997], [6.2, 0.8999999999999999], [6.2, 1.1332380757938116], [6.0, 1.1932380757938117], [5.755238030423817, 1.2666666666666666], [5.0, 1.9140135498870814], [4.244761969576183, 1.2666666666666666], [4.0, 1.1932380757938117], [3.8, 1.1332380757938116]], 'id': 'dm0', 'kind': 'gable', 'level': 0, 'overhang': 0.2, 'pitch': 6.0, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.9}}, 'gambrel/hip': {'digest': '32b258f8ec0ce425', 'dxf': 'ae737ef47822c0bb3abf08812eb49a1de1d04ffd04b9ea39cd8cef7503160498', 'exports': {'glb': '7c878a2e1d5e4f321f8037b5bca35c0500d8700e614f4145466b4cc5b3ec7d42', 'ifc': 'd48bfcb8e6006296567760efe28979d803fb6ced0f233a0e921dd72ce2a9ddd6', 'svg': 'c684b0302b6b25067d45ecbc73295da4832a86ab2e3f2ac3de7c808ed1318e87'}, 'reply': {'at': [5.0, 2.0], 'built': True, 'handle': 'a00a0000', 'hole': [[3.8, 2.9857142857142844], [4.0, 3.0285714285714276], [4.0, 2.0], [6.0, 2.0], [6.0, 3.0285714285714276], [6.2, 2.9857142857142844], [6.2, 3.382641256841421], [6.0, 3.425498399698564], [5.0, 3.6397841139842786], [4.0, 3.425498399698564], [3.8, 3.382641256841421]], 'id': 'dm0', 'kind': 'hip', 'level': 0, 'overhang': 0.2, 'pitch': 1.5, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.0}}, 'gambrel/shed': {'digest': 'a0a7496dbaefdfc2', 'dxf': '038f5a6b1e93f82ccf890684a4c429ed92f2f88c640320fefe2309493d19e468', 'exports': {'glb': '1bc11b8cb9ab5e084a2fc14523aa11533414f10c6abb4b72df51bc6385e1372a', 'ifc': 'fac4df4d02f2f3603ccf9fdd99251f108bab9ce18f9a9983b8d8f7f90302c2bc', 'svg': '86fe65ed4e62b0f1298fe1049b9f9ee537c59ff57457e12d1cd1ea98b74c578e'}, 'reply': {'at': [5.0, 0.6], 'built': True, 'handle': 'a00a0000', 'hole': [[3.8, 1.1142857142857139], [4.0, 1.1142857142857139], [4.0, 0.6], [6.0, 0.6], [6.0, 1.1142857142857139], [6.2, 1.1142857142857139], [6.2, 3.79809484920957], [6.0, 3.79809484920957], [4.0, 3.79809484920957], [3.8, 3.79809484920957]], 'id': 'dm0', 'kind': 'shed', 'level': 0, 'overhang': 0.2, 'pitch': 6.0, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.9}}, 'mansard/arched': {'digest': '516541abc41dffc4', 'dxf': 'd5248622169f9fa748d554e80f3fdc7b98b0739b776496fdc586c074ed0d0548', 'exports': {'glb': 'f8168242c77561ce7e83cbb8c0541340f0a8ed85129c9b68338b4ffe10d64fed', 'ifc': '5dfea053a0313f4175e318b283e43b3985aad8690875cd70c52c2b7619842540', 'svg': '8725e5ec2984ef7376c09b014f04236d1f74cd5872782d283668646f5c002e80'}, 'reply': {'at': [5.0, 0.3], 'built': True, 'handle': 'a00a0000', 'hole': [[3.95, 0.51129319932501], [4.0, 0.5399999999999998], [4.0, 0.3], [6.0, 0.3], [6.0, 0.5399999999999998], [6.05, 0.5112931993250104], [6.05, 0.7266997916103906], [6.0268343945043, 0.7400000000000004], [6.0, 0.8940659228537975], [5.933299078285998, 1.2202116333613937], [5.859969671204553, 1.5227343609634751], [5.780532579550554, 1.799485525939047], [5.695551982172898, 2.0484995835981428], [5.605631429058226, 2.268007983991583], [5.511409554792622, 2.4564517325227895], [5.41355554284513, 2.612492462253676], [5.312764372886717, 2.7350219392667183], [5.209751884899204, 2.8231699335741736], [5.10524969512992, 2.876310399673552], [5.0, 2.8940659228537973], [4.89475030487008, 2.876310399673552], [4.790248115100796, 2.8231699335741736], [4.687235627113283, 2.7350219392667183], [4.58644445715487, 2.612492462253676], [4.488590445207378, 2.456451732522786], [4.394368570941775, 2.2680079839915797], [4.304448017827102, 2.0484995835981428], [4.219467420449446, 1.799485525939047], [4.140030328795447, 1.5227343609634751], [4.066700921714002, 1.2202116333613937], [4.0, 0.8940659228537975], [3.9731656054957, 0.7400000000000004], [3.95, 0.7266997916103901]], 'id': 'dm0', 'kind': 'arched', 'level': 0, 'overhang': 0.05, 'rise': 0.5, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.9}}, 'mansard/eyebrow': {'digest': '2715e01f152675b8', 'dxf': 'bb37954b8103f8de66c7a6a7c362fb05a9ca8c01d9391e9848e37b653f2f108c', 'exports': {'glb': '259241f1f48dd1fcde7fa7c831a61939a76a8c80d2e44a85c1f390c9f900d0c6', 'ifc': 'e2454645a0162ac5ff997ee920cd8d7926a25c7147ddb9fca3f06b8f52798a4c', 'svg': 'bfd64713a4fe0ad0f35fff7143c93e3da5239ee6b5c3de2b7cff3f1c891776ed'}, 'reply': {'at': [5.0, 0.3], 'built': True, 'handle': 'a00a0000', 'hole': [[3.2, 0.15], [3.3499999999999996, 0.15], [3.5, 0.15], [3.65, 0.15], [3.7010437692506564, 0.15000000000000036], [3.8, 0.17459340771461987], [3.95, 0.21800597959616608], [4.1, 0.26459340771461975], [4.21400047303112, 0.3], [4.25, 0.3], [4.4, 0.3], [4.55, 0.3], [4.7, 0.3], [4.85, 0.3], [5.0, 0.3], [5.15, 0.3], [5.3, 0.3], [5.45, 0.3], [5.6, 0.3], [5.75, 0.3], [5.78599952696888, 0.3], [5.9, 0.26459340771461975], [6.05, 0.21800597959616608], [6.2, 0.1745934077146197], [6.298956230749343, 0.15], [6.35, 0.15], [6.5, 0.15], [6.65, 0.15], [6.8, 0.15], [6.8, 0.3], [6.65, 0.30613335126796776], [6.5, 0.3241154273188009], [6.35, 0.3527207793864212], [6.2, 0.38999999999999985], [6.05, 0.43341257188154625], [5.9, 0.47999999999999987], [5.75, 0.5265874281184539], [5.6, 0.5700000000000001], [5.510336464939987, 0.5922839113633036], [5.45, 0.6072792206135785], [5.3, 0.635884572681199], [5.15, 0.6538666487320322], [5.0, 0.6599999999999999], [4.85, 0.6538666487320322], [4.7, 0.635884572681199], [4.55, 0.6072792206135785], [4.4896635350600125, 0.5922839113633036], [4.4, 0.5700000000000001], [4.25, 0.5265874281184539], [4.1, 0.47999999999999987], [3.95, 0.43341257188154625], [3.8, 0.39], [3.65, 0.3527207793864212], [3.5, 0.3241154273188009], [3.3499999999999996, 0.30613335126796776], [3.2, 0.3]], 'id': 'dm0', 'kind': 'eyebrow', 'level': 0, 'overhang': 0.15, 'rise': 0.9, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 3.6, 'windowHeight': 0.15, 'windowWidth': 0.8}}, 'mansard/gable': {'digest': '243fb62ff4be26fa', 'dxf': '2e939b4851146cf855dfd837766d6d85a9c7714014a21fbd99b7beeb08f49d8d', 'exports': {'glb': '884bef06548cfed7617373a92418fb92bc88d00384da0fc299313d9411f726d5', 'ifc': '9d4c528b6a15151371a5c1b9860484ba75a0775098d5847ca2e8e944fd0bc2d4', 'svg': '5f9aa948b3869d370d96d35c9ed7aba7db3760ea2bcb1498513014b656937aa8'}, 'reply': {'at': [5.0, 0.3], 'built': True, 'handle': 'a00a0000', 'hole': [[3.8, 0.5], [4.0, 0.5399999999999998], [4.0, 0.3], [6.0, 0.3], [6.0, 0.5399999999999998], [6.2, 0.5], [6.2, 0.7154065922853801], [6.077032961426898, 0.7400000000000004], [6.0, 0.8940659228537975], [5.0, 2.8940659228537973], [4.0, 0.8940659228537975], [3.922967038573102, 0.7400000000000004], [3.8, 0.7154065922853801]], 'id': 'dm0', 'kind': 'gable', 'level': 0, 'overhang': 0.2, 'pitch': 6.0, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.9}}, 'mansard/hip': {'digest': '0a546d6cad2876f0', 'dxf': '2822a9d922dbdfaa5e289f88d6331ee642d4de2ad61812951df4c8211752af33', 'exports': {'glb': 'a46e188387b92201e87f5cb1e4f373bebf989047b44a3d9662c076e7fc6b6362', 'ifc': '46501d0f33c20a656739808a674dd275b7e69c296368eddb5f51207c602275c3', 'svg': 'a09c07174d40b3147af46878bb5877600c34e56979800266fa694aeead3c464b'}, 'reply': {'at': [5.0, 1.5], 'built': True, 'handle': 'a00a0000', 'hole': [[3.8, 2.4266666666666694], [4.0, 2.460000000000001], [4.0, 1.5], [6.0, 1.5], [6.0, 2.460000000000001], [6.2, 2.4266666666666694], [6.2, 3.251287791790201], [6.0, 3.2846211251235324], [5.0, 3.4512877917902003], [4.0, 3.2846211251235324], [3.8, 3.251287791790201]], 'id': 'dm0', 'kind': 'hip', 'level': 0, 'overhang': 0.2, 'pitch': 0.5, 'roof': 'r0', 'wallHeight': 0.24, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.0}}, 'mansard/shed': {'digest': '92b52946d61ed192', 'dxf': '46dcd6cd3e85d6d338bf4e89a8051db2034efce555f57b4135f702f2356dfd0f', 'exports': {'glb': '0a758ebcef4cc89820d81744fb0cfa31c41dc235bf264d785cb54e5c79ce069a', 'ifc': 'e2344bfcd6d65a03e25d36a23355d51f2d3aa1134de553e6cda4ba4d3ab182c9', 'svg': '3c91eb60493a6d2d83f007828f8d4388f57c4255a67fcad1f57a1d2ddb10b18f'}, 'reply': {'at': [5.0, 0.3], 'built': True, 'handle': 'a00a0000', 'hole': [[3.8, 0.5571428571428569], [4.0, 0.5571428571428569], [4.0, 0.3], [6.0, 0.3], [6.0, 0.5571428571428569], [6.2, 0.5571428571428569], [6.2, 2.082197768561392], [6.0, 2.082197768561392], [4.0, 2.082197768561392], [3.8, 2.082197768561392]], 'id': 'dm0', 'kind': 'shed', 'level': 0, 'overhang': 0.2, 'pitch': 2.0, 'roof': 'r0', 'wallHeight': 0.6, 'wallThickness': 0.15, 'width': 2.0, 'windowHeight': 0.48, 'windowWidth': 0.9}}}
BOX = [cmd('wall', {"points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": True, "thickness": 0.2, "height": 2.7})]


def roof(style, pitch, **extra):
    p = {"style": style, "pitch": pitch, "overhang": 0.5}
    p.update(extra)
    return cmd('roofauto', p)


def dormer(at, kind, **extra):
    p = {"at": at, "kind": kind, "width": 1.6, "pitch": 6, "wallHeight": 0.6, "windowWidth": 0.9, "windowHeight": 0.48}
    p.update(extra)
    return cmd('dormer', p)


def digest_of(path):
    return hashlib.sha256(open(path, 'rb').read()).hexdigest()


def dormer_row(rows, nth=-1):
    rows = objects_named(inspected(rows, nth), 'dormers', 'dormers')
    if len(rows) != 1:
        fail(f"one dormer in the inspect: {rows}")
    return rows[0]


def under_arch(y):
    # Arched roof on Box B: circle of radius 4.65 through (0.1, -1.51) and (4.1, 2.46),
    # underside 2.7 + height(y + 0.1).
    x = y + 0.1
    return 2.7 - 2.19 + math.sqrt(4.65 ** 2 - (x - 4.1) ** 2)


def under_wave(y):
    # Curved roof on Box B: wave of far 4.1 and rise 2.05, underside 2.7 + height(y + 0.1).
    return 2.7 + 2.05 * (1.0 - math.cos(math.pi * (y + 0.1) / 4.1)) / 2.0


def under_flat(y):
    return 2.7 + 0.02 * (y + 0.1)


# 1. The bent roofs keep their replies, digests and export bytes, as recorded.
KINDS = [('gable', [5, 0.6], 6, 0.6, 0.9, 0.48), ('shed', [5, 0.6], 6, 0.6, 0.9, 0.48),
         ('arched', [5, 0.6], 6, 0.6, 0.9, 0.48), ('eyebrow', [5, 0.6], 6, 0.6, 0.8, 0.3),
         ('hip', [5, 2.0], 1.5, 0.6, 0.0, 0.48)]
for key, want in sorted(BENT_BASELINE.items()):
    style, kind = key.split('/')
    kp, wh, ww, whh = [(p, w, a2, b) for k, a, p, w, a2, b in KINDS if k == kind][0]
    at = [5, 0.6]
    if style == 'mansard':
        at = [5, 0.3] if kind != 'hip' else [5, 1.5]
        if kind == 'hip': kp, wh, ww = 0.5, 0.24, 0.0
        if kind == 'shed': kp = 2
        if kind == 'eyebrow': whh = 0.15
    if kind == 'hip' and style == 'gambrel': at = [5, 2.0]
    extra = {"rise": 0.9, "width": 3.6} if kind == 'eyebrow' else {}
    p = {"at": at, "kind": kind, "width": 2.0, "pitch": kp, "wallHeight": wh, "windowWidth": ww, "windowHeight": whh, **extra}
    outs = {fmt: os.path.join(TMP, f'{style}-{kind}.{fmt}') for fmt in ('glb', 'ifc', 'svg')}
    cmds = BOX + [cmd('roomdetect', {}), roof(style, 20 if style == 'gambrel' else 30), cmd('dormer', p), SH_DIGEST] + \
           [cmd('export', {"path": outs[fmt], "format": fmt}) for fmt in ('glb', 'ifc', 'svg')]
    rc, rr, so, se = run(cmds, save=os.path.join(TMP, f'{style}-{kind}.dxf'), expect_ok=False)
    if rc != 0 or errors(se):
        fail(f'bent baseline {key}: {errors(se)[:2]}')
    got = [r for r in rr if isinstance(r, dict) and r.get('id') == 'dm0'][0]
    if got != want['reply']:
        fail(f'bent baseline {key}: the reply changed')
    if reply_with(rr, 'digest')['digest'] != want['digest']:
        fail(f'bent baseline {key}: the build3d digest changed')
    for fmt, path in outs.items():
        if digest_of(path) != want['exports'][fmt]:
            fail(f'bent baseline {key}: the {fmt} export bytes changed')
    if digest_of(os.path.join(TMP, f'{style}-{kind}.dxf')) != want['dxf']:
        fail(f'bent baseline {key}: the dxf bytes changed')
print('ok: gambrel and mansard dormers give the same reply, digest and bytes')

# 2. A gable dormer on each curved roof: probes inside, in its wall, beside it
#    and along the valleys, against the underside worked out by hand.
for style, at, under in [('arched', [5, 0.3], under_arch), ('curved', [5, 1.2], under_wave)]:
    BASE = BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable')]
    rr = sh_go(BASE + [cmd('arch.inspect', {"dormers": True})], f'{style} gable dormer')
    d = dormer_row(rr)
    if not d['built']:
        fail(f'a gable dormer stands on a {style} roof: {d}')
    cases = []
    # Inside the hole, just above the main underside: nothing.
    cases.append(([5.0, at[1] + 0.5, under(at[1] + 0.5) + 0.01], None))
    cases.append(([5.0, at[1] + 0.9, under(at[1] + 0.9) + 0.01], None))
    # In its cheek: the wall between the main underside and the dormer's facet.
    cases.append(([at[0] - 0.72, at[1] + 0.3, under(at[1] + 0.3) + 0.1], 'dormer'))
    cases.append(([at[0] + 0.72, at[1] + 0.3, under(at[1] + 0.3) + 0.1], 'dormer'))
    # Beside it: the main roof.
    cases.append(([2.0, at[1] + 0.5, under(at[1] + 0.5) + 0.01], 'roof'))
    cases.append(([8.0, at[1] + 0.5, under(at[1] + 0.5) + 0.01], 'roof'))
    # Inside the dormer, above the main slab and below its ridge.
    cases.append(([5.0, at[1] + 0.2, under(at[1] + 0.2) + 0.5], None))
    rr = sh_go(BASE + [probe_cmd([p for p, _ in cases])], f'{style} probes')
    expect_hits(rr, cases, f'{style} gable dormer')
    print(f'ok: {style} gable dormer stands, probes inside, in its wall and beside it agree')

# 3. Rays from above on a fine grid over the whole dormer (every 2 cm): at
#    half a metre above the main underside, every point inside the hole hits
#    the dormer's own roof and every point outside hits nothing — the dormer's
#    top is never lower than the roof was without it, and no facet gap shows.
for style, at, under in [('arched', [5, 0.3], under_arch), ('curved', [5, 1.2], under_wave)]:
    BASE = BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable')]
    rr = sh_go(BASE + [cmd('arch.inspect', {"dormers": True})], f'{style} grid')
    hole = dormer_row(rr)['hole']
    def in_hole(x, y):
        inside, j = False, len(hole) - 1
        for i in range(len(hole)):
            (xi, yi), (xj, yj) = hole[i], hole[j]
            if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
                inside = not inside
            j = i
        return inside
    pts, want = [], []
    x = at[0] - 1.4
    while x <= at[0] + 1.4 + 1e-9:
        y = at[1] - 0.2
        while y <= at[1] + 1.6 + 1e-9:
            # Inside the facet's reach the probe height may fall under the facet
            # (in the eave overhang), so only the hole itself and the clear
            # ground outside the reach are asserted.
            if not (at[0] - 1.0 <= round(x, 3) <= at[0] + 1.0 and at[1] - 0.2 <= round(y, 3) <= at[1] + 1.0) or (in_hole(round(x, 3), round(y, 3)) and abs(round(x, 3) - at[0]) <= 0.7 and round(y, 3) >= at[1] + 0.3):
                if in_hole(round(x, 3), round(y, 3)):
                    # Just above the dormer's facet underside at this `u`.
                    lift = 0.33 if style == 'arched' else 0.245
                    facet = under(at[1]) + lift + 0.6 + 0.4 - 0.5 * abs(round(x, 3) - at[0])
                    pts.append([round(x, 3), round(y, 3), facet + 0.1])
                    want.append('dormer')
                else:
                    pts.append([round(x, 3), round(y, 3), under(round(y, 3)) + 0.9])
                    want.append(None)
            y += 0.02
        x += 0.02
    for i in range(0, len(pts), 800):
        chunk, chunk_want = pts[i:i + 800], want[i:i + 800]
        rr = sh_go(BASE + [probe_cmd(chunk)], f'{style} fine grid {i}')
        expect_hits(rr, list(zip(chunk, chunk_want)), f'{style} fine grid over the dormer')
    print(f'ok: {style} fine grid: the dormer roof covers its hole everywhere')
    # And just above the main underside: the hole is cut (nothing there) and the
    # main roof is whole outside it, away from the edge itself.
    def near_edge(x, y):
        for a, b in zip(hole, hole[1:] + hole[:1]):
            dx, dy = b[0] - a[0], b[1] - a[1]
            t = max(0.0, min(1.0, ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy or 1.0)))
            if (x - (a[0] + t * dx)) ** 2 + (y - (a[1] + t * dy)) ** 2 < 0.05 ** 2:
                return True
        return False
    pts, want = [], []
    x = at[0] - 1.4
    while x <= at[0] + 1.4 + 1e-9:
        y = at[1] - 0.2
        while y <= at[1] + 1.6 + 1e-9:
            if not near_edge(round(x, 3), round(y, 3)) and abs(round(x, 3) - at[0]) <= 0.6 and round(y, 3) >= at[1] + 0.3:
                pts.append([round(x, 3), round(y, 3), under(round(y, 3)) + 0.01])
                want.append(None if in_hole(round(x, 3), round(y, 3)) else 'roof')
            y += 0.02
        x += 0.02
    for i in range(0, len(pts), 800):
        chunk, chunk_want = pts[i:i + 800], want[i:i + 800]
        rr = sh_go(BASE + [probe_cmd(chunk)], f'{style} hole grid {i}')
        expect_hits(rr, list(zip(chunk, chunk_want)), f'{style} hole grid over the dormer')
    print(f'ok: {style} hole grid: the hole is cut and the roof whole outside it')

# 4. All five kinds on each curved roof at a place that fits, skylights refused
#    naming skylights only, and the frame reply says a curved roof has none.
for style, at in [('arched', [5, 0.3]), ('curved', [5, 1.2])]:
    for kind, extra in [('gable', {}), ('hip', {}), ('arched', {}),
                        ('eyebrow', {"rise": 0.9, "width": 3.6, "windowWidth": 0.8, "windowHeight": 0.3, "wallHeight": 0.0}),
                        ('shed', {"pitch": 3.6 if style == 'arched' else 1})]:
        rr = sh_go(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, kind, **extra),
                          cmd('arch.inspect', {"dormers": True})], f'{kind} on {style}')
        if not dormer_row(rr)['built']:
            fail(f'{kind} stands on a {style} roof at {at}')
    print(f'ok: all five kinds stand on a {style} roof')
    rc, rr, so, se = run(BOX + [cmd('roomdetect', {}), roof(style, 6),
                                 cmd('skylight', {"at": [5, 1.2], "width": 0.8, "length": 1.2})], expect_ok=False)
    errs = errors(se)
    if len(errs) != 1 or 'skylight' not in errs[0].lower() or 'dormer' in errs[0].lower():
        fail(f'a skylight on {style} is refused naming skylights only: {errs}')
    print(f'ok: skylights stay refused on a {style} roof, naming skylights only')

# 5. Flat roof: a small house of four walls and its own roof, hole the size of
#    its inside, parapet untouched, deck underside 2.7 + 0.02 * (y + 0.1).
for kind in ['gable', 'hip', 'shed', 'arched']:
    BASE = BOX + [cmd('roomdetect', {}), roof('flat', 6), dormer([5, 2.0], kind, width=2.0)]
    rr = sh_go(BASE + [cmd('arch.inspect', {"dormers": True})], f'flat {kind} dormer')
    d = dormer_row(rr)
    if not d['built']:
        fail(f'a {kind} dormer stands on a flat roof: {d}')
    # As deep as it is wide: the inside runs one width back from the front.
    want_hole = [[4.15, 2.15], [5.85, 2.15], [5.85, 3.85], [4.15, 3.85]]
    if sorted(map(tuple, d['hole'])) != sorted(map(tuple, want_hole)):
        fail(f'the flat {kind} dormer hole is its inside: {d["hole"]} != {want_hole}')
    cases = [([5.0, 2.5, under_flat(2.5) + 0.3], None),
             ([5.0, 2.5, under_flat(2.5) + 0.01], None),
             ([4.075, 2.5, under_flat(2.5) + 0.01], 'roof'),
             ([4.075, 2.5, under_flat(2.5) + 0.3], 'dormer'),
             ([5.0, 2.075, under_flat(2.5) + 0.3], 'dormer'),
             ([5.0, 3.925, under_flat(2.5) + 0.3], 'dormer'),
             ([2.0, 2.5, under_flat(2.5) + 0.01], 'roof')]
    rr = sh_go(BASE + [probe_cmd([p for p, _ in cases])], f'flat {kind} probes')
    expect_hits(rr, cases, f'flat {kind} dormer')
    print(f'ok: flat {kind} dormer stands, hole is its inside, walls and deck probe agree')
# With a parapet the dormer stands inside the deck and the parapet is untouched.
rr = sh_go(BOX + [cmd('roomdetect', {}), roof('flat', 6, parapetHeight=0.6), dormer([5, 1.5], 'gable', width=2.0),
                  cmd('arch.inspect', {"dormers": True})], 'flat parapet dormer')
if not dormer_row(rr)['built']:
    fail('a dormer stands inside a parapet deck')
print('ok: a dormer stands inside a parapet deck')

# 6. Every style of roof.edit once: the check goes through the list and fails
#    when a style is missing.
for style in ['hip', 'gable', 'shed', 'flat', 'gambrel', 'mansard', 'dutchGable', 'halfHip', 'arched', 'curved']:
    sh_go(BOX + [cmd('roomdetect', {}), roof('gable', 6), cmd('roof.edit', {"id": "r0", "style": style}),
                 cmd('arch.inspect', {"roofs": True})], f'roof.edit to {style}')
print('ok: roof.edit takes every style, hip to curved')

# 7. Framing: on gambrel and mansard the cut rafters end at headers and the
#    dormer hole has trimmers; on arched and curved the reply says the dormer
#    has no frame there.
def framing_of(cmds, what):
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f'{what}: refused: {errors(se)[:3]}')
    return reply_with(rr, 'framing')['framing']
for style, pitch, at in [('gambrel', 20, [5, 0.6]), ('mansard', 30, [5, 0.3])]:
    f = framing_of(BOX + [cmd('roomdetect', {}), roof(style, pitch),
                          dormer(at, 'gable', width=2.0), cmd('framing', {"enabled": True}),
                          cmd('arch.inspect', {"framing": True, "members": True})], f'framing on {style}')
    if not f['members'].get('header') or not f['members'].get('trimmer'):
        fail(f'{style} dormer hole has headers and trimmers: {f["members"]}')
    print(f'ok: {style} dormer hole ends at headers with trimmers beside it')
for style, at in [('arched', [5, 0.3]), ('curved', [5, 1.2])]:
    f = framing_of(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable'),
                          cmd('framing', {"enabled": True}),
                          cmd('arch.inspect', {"framing": True, "members": True})], f'framing on {style}')
    notes = [n.get('note', '') for n in f.get('notes', [])]
    if not any('curved' in n and 'not framed' in n for n in notes) or not any('dormer' in n and 'not framed' in n for n in notes):
        fail(f'{style} framing says the dormer has no frame there: {notes}')
    print(f'ok: {style} framing says the dormer has no frame there')

# 8. Sections and elevations through the dormer show its outline, and IFC and
#    glTF contain it: more strokes than the same house without a dormer.
def svg_strokes(cmds, out):
    sh_go(cmds + [cmd('export', {"path": out, "format": "svg"})], 'svg export')
    return len(sh_svg_strokes(out)[0])
for style, at in [('arched', [5, 0.3]), ('curved', [5, 1.2]), ('flat', [5, 2.0])]:
    base = BOX + [cmd('roomdetect', {}), roof(style, 6)]
    for view, what in [({"from": [5, -1], "to": [5, 9]}, 'section'), ({"side": "south"}, 'elevation')]:
        with_d = svg_strokes(base + [dormer(at, 'gable', width=1.6), cmd(what, view)], os.path.join(TMP, f'{style}-{what}-with.svg'))
        without = svg_strokes(base + [cmd(what, view)], os.path.join(TMP, f'{style}-{what}-without.svg'))
        if with_d <= without:
            fail(f'{style} {what} draws the dormer: {with_d} strokes with, {without} without')
    out = os.path.join(TMP, f'{style}.glb')
    sh_go(base + [dormer(at, 'gable', width=1.6), cmd('export', {"path": out, "format": "glb"})], f'{style} glb')
    j, _ = glb(out)
    names = [n.get('name', '') for n in j['nodes']]
    if not any(n == 'dormer-dm0' for n in names) or not any(n.startswith('dormer-dm0-wall') for n in names):
        fail(f'{style} glTF contains the dormer: {[n for n in names if "dormer" in n]}')
    out = os.path.join(TMP, f'{style}.ifc')
    sh_go(base + [dormer(at, 'gable', width=1.6), cmd('export', {"path": out, "format": "ifc"})], f'{style} ifc')
    if 'dormer-dm0' not in open(out).read():
        fail(f'{style} IFC contains the dormer')
    print(f'ok: {style} dormer shows in section and elevation, and in glTF and IFC')

# 9. Neighbours: move, rotate 30, mirror, copy, undo, save and open, a style
#    change with a dormer on it, and incremental equals fresh.
for style, at, extra in [('arched', [5, 0.3], {}), ('curved', [5, 1.2], {}), ('flat', [5, 1.2], {"width": 2.0})]:
    START = BOX + [cmd('roomdetect', {}), roof('gable', 6), dormer(at, 'gable', width=1.6)]
    rr = sh_go(START + [cmd('roof.edit', {"id": "r0", "style": style}), SH_DIGEST_INC, SH_DIGEST,
                        cmd('arch.inspect', {"dormers": True})], f'{style} by edit')
    if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
        fail(f'incremental build after editing to {style} matches a fresh build')
    if not dormer_row(rr)['built']:
        fail(f'the dormer stands after the style change to {style}')
    rr = sh_go(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable', **extra),
                      cmd('arch.inspect', {"dormers": True})], f'{style} handle')
    handle = dormer_row(rr)['handle']
    for edit, what in [(cmd('move', {"handles": [handle], "delta": [1, 0]}), 'moved'),
                       (cmd('rotate', {"handles": [handle], "base": at, "angle": 30}), 'turned 30 degrees'),
                       (cmd('mirror', {"handles": [handle], "p1": [at[0], 0], "p2": [at[0], 1], "erase": True}), 'mirrored')]:
        rr = sh_go(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable', **extra), edit,
                          SH_DIGEST_INC, SH_DIGEST, cmd('arch.inspect', {"dormers": True})], f'{style} dormer {what}')
        if reply_with(rr, 'digest', 0)['digest'] != reply_with(rr, 'digest', 1)['digest']:
            fail(f'incremental build after the {style} dormer is {what} matches a fresh build')
        if not dormer_row(rr)['built']:
            fail(f'the {style} dormer {what} still stands')
    rr = sh_go(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable', **extra),
                      cmd('copy', {"handles": [handle], "delta": [3, 0]}), cmd('arch.inspect', {"dormers": True})], f'{style} dormer copied')
    rows = objects_named(inspected(rr), 'dormers', 'dormers')
    if len(rows) != 2 or not all(r['built'] for r in rows):
        fail(f'the copied {style} dormer stands beside the first: {rows}')
    rr = sh_go(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable', **extra),
                      cmd('move', {"handles": [handle], "delta": [1, 0]}), 'undo {}',
                      cmd('arch.inspect', {"dormers": True})], f'{style} undo the move')
    if any(abs(a - b) > 1e-6 for a, b in zip(dormer_row(rr)['at'], at)):
        fail(f'undo puts the {style} dormer back')
    dxf = os.path.join(TMP, f'{style}.dxf')
    rc, rr, so, se = run(BOX + [cmd('roomdetect', {}), roof(style, 6), dormer(at, 'gable', **extra)], save=dxf, expect_ok=False)
    if rc != 0 or errors(se):
        fail(f'saving the {style} dormer: {errors(se)[:2]}')
    rr = sh_go([cmd('arch.inspect', {"dormers": True})], f'reopen the {style} dormer', file=dxf)
    if not dormer_row(rr)['built']:
        fail(f'the {style} dormer stands after save and open')
    print(f'ok: {style} dormer edits, copies, undoes, saves and opens, incremental equals fresh')

# 10. Hostile: a dormer on a flat roof beside the parapet that would cross it,
#     one larger than the roof, one whose level has two roofs over each other,
#     and an eyebrow on a flat roof.
for what, cmds in [
    ('flat beside the parapet', BOX + [cmd('roomdetect', {}), roof('flat', 6, parapetHeight=0.6),
                                       dormer([0.3, 2.0], 'gable', width=2.0)]),
    ('flat larger than the roof', BOX + [cmd('roomdetect', {}), roof('flat', 6),
                                         dormer([5, 4], 'gable', width=12.0)]),
    ('arched larger than the roof', BOX + [cmd('roomdetect', {}), roof('arched', 6),
                                           dormer([5, 0.3], 'gable', width=12.0)]),
    ('eyebrow on a flat roof', BOX + [cmd('roomdetect', {}), roof('flat', 6), dormer([5, 2.0], 'eyebrow')]),
    ('skylight on a flat roof', BOX + [cmd('roomdetect', {}), roof('flat', 6),
                                        cmd('skylight', {"at": [5, 2.0], "width": 0.8, "length": 1.2})]),
]:
    rc, rr, so, se = run(cmds, expect_ok=False)
    if rc == 0 and not errors(se):
        fail(f'a dormer {what} is refused')
    if not errors(se):
        fail(f'a dormer {what} is refused')
    print(f'ok: hostile, {what}: {errors(se)[0][:90]}')
# Two roofs over each other on one level: the second roofauto replaces the
# first, and the dormer stands on the roof that is there.
rr = sh_go(BOX + [cmd('roomdetect', {}), roof('gable', 6), roof('flat', 6), dormer([5, 1.2], 'gable', width=1.6),
                  cmd('arch.inspect', {"dormers": True})], 'two roofs over each other')
if not dormer_row(rr)['built']:
    fail('a dormer stands on the roof that replaced the other')
print('ok: two roofs over each other leave the dormer on the roof that is there')

# 11. Dormer roofs are framed: a gable dormer on a straight roof has its own
#     rafters at the main roof's spacing and a ridge, named by the dormer,
#     counted and exported; a shed on a flat roof has rafters and no ridge;
#     a curved dormer roof has none, and says so. Framing off, nothing.
def framed_dormer(style, pitch, at, kind, **extra):
    rr = sh_go(BOX + [cmd('roomdetect', {}), roof(style, pitch), dormer(at, kind, **extra),
                      cmd('framing', {"enabled": True}),
                      cmd('arch.inspect', {"framing": True, "members": True, "count": True})], f'framed {kind} on {style}')
    return reply_with(rr, 'framing', -1)['framing']
f = framed_dormer('gable', 6, [5, 1.2], 'gable', width=2.0)
listed = {m['id'] for m in f['memberList']}
rafters = {m['id'] for m in f['memberList'] if m['id'].startswith('dm0/') and m['role'] == 'rafter'}
assert rafters, f'a gable dormer has its own rafters: {sorted(listed)[:12]}'
assert any(m['id'].startswith('dm0/') and m['role'] == 'ridge' for m in f['memberList']), 'a gable dormer has a ridge'
assert any('walls' in n.get('note', '') and 'not framed' in n.get('note', '') for n in f['notes']), f"the dormer's walls say they are not framed: {f['notes']}"
counted = {i for row in f['count'] for i in row['ids']}
assert rafters <= counted, 'the count carries the dormer rafters'
f = framed_dormer('flat', 6, [5, 2.0], 'shed', width=2.0)
assert any(m['id'].startswith('dm0/') and m['role'] == 'rafter' for m in f['memberList']), 'a shed on a flat roof has rafters'
assert not any(m['id'].startswith('dm0/') and m['role'] in ('ridge', 'hip') for m in f['memberList']), 'a shed has no ridge or hips'
f = framed_dormer('gable', 6, [5, 1.2], 'arched', width=2.0)
assert not any(m['id'].startswith('dm0/') for m in f['memberList']), 'a curved dormer roof has no frame'
assert any('curved' in n.get('note', '') and 'not framed' in n.get('note', '') for n in f['notes']), f"a curved dormer roof says it has no frame: {f['notes']}"
BASE = BOX + [cmd('roomdetect', {}), roof('gable', 6), dormer([5, 1.2], 'gable', width=2.0)]
rr = sh_go(BASE + [cmd('arch.inspect', {"framing": True, "members": True})], 'no framing, no dormer members')
assert not any(m['id'].startswith('dm0/') for m in reply_with(rr, 'framing')['framing']['memberList']), 'framing off: nothing of the dormer'
out = os.path.join(TMP, 'framed.glb')
sh_go(BASE + [cmd('framing', {"enabled": True, "show": "house"}), cmd('export', {"path": out, "format": "glb"})], 'framed glb')
j, _ = glb(out)
names = [n.get('name', '') for n in j['nodes']]
assert any(n == 'dormer-dm0-frame-rafter' for n in names), f'glTF carries the dormer rafters: {[n for n in names if "dm0" in n]}'
out = os.path.join(TMP, 'framed.ifc')
sh_go(BASE + [cmd('framing', {"enabled": True, "show": "house"}), cmd('export', {"path": out, "format": "ifc"})], 'framed ifc')
assert 'dormer-dm0-frame-rafter' in open(out).read(), 'IFC carries the dormer rafters'
print('ok: dormer roofs are framed, named, counted and exported; curved dormers say they have no frame')
print('PASS 05')
