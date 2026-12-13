# Every shader of every 3D pipeline is in one registry and a native test translates each to GLSL ES 3.00.
# needs: p29-shader-registry, p29-webgl2-shadow-compare
import os, re, subprocess
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p29lib.inc')).read())
REG = os.path.join(ROOT, 'crates', 'render3d', 'src', 'shader_registry.rs')
TEST = os.path.join(ROOT, 'crates', 'ui-egui', 'tests', 'webgl2_shaders.rs')
if not os.path.isfile(REG) or not os.path.isfile(TEST):
    fail('there is no native test that translates every 3D pipeline shader to GLSL ES 3.00 (crates/render3d/src/shader_registry.rs and crates/ui-egui/tests/webgl2_shaders.rs)')
bad = []
for top, only in ((os.path.join(ROOT, 'crates', 'render3d', 'src'), None), (os.path.join(ROOT, 'crates', 'ui-egui', 'src'), ('pane3d', 'view3d'))):
    for d, _, files in os.walk(top):
        for f in files:
            p = os.path.join(d, f)
            if not f.endswith('.rs') or p == REG or (only and not f.startswith(only)):
                continue
            if 'create_shader_module' in open(p, encoding='utf-8', errors='replace').read():
                bad.append(os.path.relpath(p, ROOT))
if bad:
    fail('a 3D shader module is created outside the registry, so the test cannot cover it: ' + ', '.join(sorted(bad)))
labels = re.findall(r'label:\s*"([^"]+)"', open(REG).read())
for want in ('mesh', 'mesh-shadow', 'lit-mesh', 'shadow-depth', 'shadow-depth-clip', 'backdrop', 'line', 'warp', 'blit'):
    if want not in labels:
        fail('the registry does not list the shader ' + want + ': ' + json.dumps(labels))
p = subprocess.run(['cargo', 'test', '-q', '-p', 'cadcraft-ui-egui', '--test', 'webgl2_shaders', '--', '--nocapture', '--test-threads=1'],
                   cwd=ROOT, capture_output=True, text=True, timeout=1500)
text = p.stdout + p.stderr
if p.returncode != 0:
    fail('a 3D shader does not translate to GLSL ES 3.00 (the web view without WebGPU):' + chr(10) + text[-2500:])
for l in labels:
    if ('webgl2 shader ' + l + ': ok') not in text and ('webgl2 shader ' + l + ': compute only') not in text:
        fail('the test did not translate the registry shader ' + l)
for l in ('mesh', 'mesh-shadow', 'lit-mesh', 'shadow-depth', 'shadow-depth-clip', 'backdrop', 'line', 'warp', 'blit'):
    if ('webgl2 shader ' + l + ': ok') not in text:
        fail('the shader ' + l + ' is drawn on the web and must translate, not be skipped')
m = re.search(r'test result: ok\. (\d+) passed', text)
if not m or int(m.group(1)) < 3:
    fail('webgl2_shaders must hold three tests (every shader translates, a depth textureLoad does not, only compute shaders are skipped):' + chr(10) + text[-800:])
print('PASS')
