#!/usr/bin/env python3
# Energy, by hand, through the real solver: a real Scene3d, a closed box of six faces with a room
# and its space. The test hook makes every face give off 1 (direct light pi over reflectance), so
# the faces of EVERY usable probe divided by pi are 1, 1.5, 1.75, 1.875 and 1.9375 for bounces 0 to
# 4 with reflectance 0.5, and 1, 2, 3, 4, 5 with reflectance 1 (test only, cut off), to 1 %. This
# is the solver's own iteration, run by cargo.
import os, subprocess, sys
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
env = dict(os.environ)
env.setdefault('CARGO_PROFILE_DEV_DEBUG', '0')
env.setdefault('CARGO_PROFILE_TEST_DEBUG', '0')
p = subprocess.run(['cargo', 'test', '-p', 'cadcraft-render3d', '--lib', 'probes::tests::energy_through_the_solver',
                    '--', '--nocapture'], capture_output=True, text=True, timeout=1800, cwd=ROOT, env=env)
print((p.stdout + p.stderr)[-2000:])
if p.returncode != 0 or '1 passed' not in p.stdout:
    fail = lambda m: (print("FAIL: " + m), sys.exit(1))
    fail(f"the energy unit test does not pass (rc={p.returncode})")
print("ok: closed box 1, 1.5, 1.75, 1.875, 1.9375; reflectance 1 adds exactly 1")
print("PASS 02")
