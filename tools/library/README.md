# tools/library — catalog tools

These tools turn external catalogs (Sweet Home 3D, NVIDIA SimReady,
SimHome) into CADCraft library packages. The swarm builds the tools and
their tests on synthetic inputs; running them on the supplied catalogs,
committing the small core, publishing the packages and indexing SimHome on
NAS02 are the operator's job.

## The pipeline, in order

1. **Fetch** — download the catalogs to a working directory on NAS02.

    ```
    mkdir -p /nas02/cadcraft-catalogs
    # download the Sweet Home 3D, SimReady and SimHome catalogs into /nas02/cadcraft-catalogs
    ```

2. **sh3d convert** — convert the Sweet Home 3D models (`.scm`) to `.glb`
   with the external converter, one pass per model.

    ```
    python3 tools/library/simhome.py --from /nas02/cadcraft-catalogs/simhome \
        --out /nas02/cadcraft-catalogs/simhome-glb \
        --converter 'blender -b --python convert.py {src} {dst}'
    ```

3. **textures** — extract the catalog textures into the package.

    ```
    python3 tools/library/textures.py --in /nas02/cadcraft-catalogs --out /nas02/cadcraft-catalogs/textures
    ```

4. **simready** — convert the NVIDIA SimReady catalog and write
   `catalog.json` (name `NVIDIA SimReady`, licence `CC-BY-4.0`). Only the
   assets whose labels match the home table are kept (faucet, sink, toilet,
   bathtub, shower; socket/outlet, switch; lamp, light; refrigerator, oven,
   microwave, washer, dryer, dishwasher; blinds, curtain; chair, sofa, bed,
   table, desk, cabinet, shelf).

    ```
    python3 tools/library/simready.py \
        --index /nas02/cadcraft-catalogs/simready/INDEX.json \
        --assets /nas02/cadcraft-catalogs/simready \
        --out /nas02/cadcraft-catalogs/simready-out \
        --converter 'blender -b --python convert.py {src} {dst}'
    ```

5. **package** — assemble the package (items, files, licence).

    ```
    python3 tools/library/package.py --in /nas02/cadcraft-catalogs/simready-out --out /tmp/simready-package
    ```

6. **attribution** — check that every asset has a row in
   `ATTRIBUTION.md`.

    ```
    python3 tools/library/attribution.py --check
    ```

## What is where

- **Committed to this repository:** the tools, their tests, and the small
  core of converted assets that is redistributed (CC0, CC BY or ours).
  SimHome is never committed: `simhome.py` refuses to write inside a git
  work tree, and its output goes to `library.local {path: OUT, licence:
  'research only', noRedistribution: true, dedupe: true}`.
- **Release assets on the fork:** the full library packages (the SimReady
  package and friends), published from the fork.
- **NAS02:** the original catalog downloads and the SimHome index. They
  stay on the storage and are never pushed.

Run the tool tests with `python3 tools/library/test_simready.py`.
