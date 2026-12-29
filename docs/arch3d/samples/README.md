# Sample plans

Two houses and a kitchen, each built and rendered by arch3d from a plain list of commands. The program contains the
plans: they are on the start page, on the **Start** tab and under **File > Sample Plans...**, and a click opens one as a new drawing.

![The craftsman house at dusk, rendered by arch3d](renders/craftsman-dusk.jpg)

| Picture | Plan | Commands | What it shows |
|---|---|---|---|
| [Craftsman house at dusk](renders/craftsman-dusk.jpg) | [house](craftsman/house.json), [dusk](craftsman/dusk.json) | 2,868 | The house below after sunset: lamps in the rooms, on the porch and along the path |
| [Craftsman house by day](renders/craftsman-day.jpg) | [house](craftsman/house.json), [day](craftsman/day.json) | 2,864 | A gable roof with a shed dormer, a porch with tapered posts on stone piers, arched and braced beams, exterior trim, siding over a stone base, a garden with a path and planted beds |
| [Modern house by day](renders/modern-day.jpg) | [house](modern/house.json), [day](modern/day.json) | 1,395 | Two levels under flat roofs, the upper one set across the lower, cast concrete walls, timber boards, large windows in metal frames, a terrace and a fire pit |
| [Modern house at dusk](renders/modern-dusk.jpg) | [house](modern/house.json), [dusk](modern/dusk.json) | 1,396 | The same house at the blue hour with its lamps, light strips and the fire lit |
| [Kitchen](renders/kitchen.jpg) | [kitchen](kitchen/kitchen.json) | 509 | Base, wall and tall cabinets, an island, a backsplash, ceiling beams, moldings, daylight through three windows |

A house is one file, and day and dusk are small ones that add the sky, the lights and the camera. Most commands of the
houses place plants: the craftsman lawn alone is about 2,200 patches of grass.

## The catalog

The models, materials and skies are not in this repository. They are in one catalog, `arch3d-samples`: 201 MB to download,
462 MB on your disk, with 289 models, 16 materials and 4 skies. Open a plan and press **Download** in the question. The real
things then replace the plain shapes in the open plan. You download the catalog once, for all five plans.

Without it you still see a house in its garden, with plain shapes of the right size and colour and a plain sky. To download it
later, choose **Architecture > Library > Catalogs of This Drawing > Catalog List**.

On the command line, `--download-packs` downloads it before the first step, as in the command below. The file
[pack.json](pack.json) names the catalog and gives its address, size and checksum; it always comes first. You can also
get it by hand:

```sh
curl -L -o arch3d-samples.zip https://github.com/andydhamm/arch3d-extras/releases/download/arch3d-samples-1/arch3d-samples-1.zip
echo "68d1e800c3eb03c51f3829451e26fc0f3e2827e638a1a2639dae2bddbf99a70f  arch3d-samples.zip" | sha256sum -c
unzip -q arch3d-samples.zip -d arch3d-samples
cargo run --release -p cadcraft-cli -- run --cmd 'library.install {"path": "arch3d-samples"}'
```

## Build and render

This makes the picture above. It needs a graphics card that the path tracer can use. If you already have the catalog,
nothing is downloaded. Without `--download-packs` and without the catalog, the picture shows plain shapes:

```sh
cargo run --release -p cadcraft-cli -- run --metric --download-packs \
  --cmd-file docs/arch3d/samples/pack.json \
  --cmd-file docs/arch3d/samples/craftsman/house.json \
  --cmd-file docs/arch3d/samples/craftsman/dusk.json \
  --cmd 'render {"path": "craftsman-dusk.png", "camera": "Main"}'
```

In the program, open the plan and press **Render This Picture** in the 3D view. That makes the same picture, whatever the size
of the window; **Save PNG** writes it in its full size.

The camera `Main` of each plan holds the view, the sun, the exposure, the film and the settings below. Values given to
`render` win over the camera's. The other pictures differ only in the files:

| Picture | Files | `size` | `spp` | `bounces` | `denoise` | GeForce RTX 5080 | GeForce RTX 5070 |
|---|---|---|---|---|---|---|---|
| Craftsman house at dusk | `craftsman/house.json`, `craftsman/dusk.json` | 1600 x 900 | 384 | 6 | learned | 80 s | 155 s |
| Craftsman house by day | `craftsman/house.json`, `craftsman/day.json` | 1600 x 900 | 256 | 6 | learned | 50 s | 91 s |
| Modern house by day | `modern/house.json`, `modern/day.json` | 1600 x 900 | 128 | 6 | learned | 41 s | 65 s |
| Modern house at dusk | `modern/house.json`, `modern/dusk.json` | 1600 x 900 | 128 | 6 | learned | 33 s | 71 s |
| Kitchen | `kitchen/kitchen.json` | 1600 x 900 | 512 | 6 | learned | 164 s | 282 s |

The times run from the start of the program to the finished picture. A render took up to 3.5 GB of the card's memory and
up to 7 GB of the computer's. For a quick look, give
`"spp": 16`, or `"final": false` for the picture the 3D view shows.

To open a house in the window instead, use the sample plans of the start page, or save it as a drawing:

```sh
cargo run --release -p cadcraft-cli -- run --metric --download-packs \
  --cmd-file docs/arch3d/samples/pack.json \
  --cmd-file docs/arch3d/samples/craftsman/house.json \
  --cmd-file docs/arch3d/samples/craftsman/dusk.json \
  --save craftsman.dxf
```

The drawing takes about 22 MB, most of it the evening sky, whose brightness the plan sets itself (by day the
drawing takes under 4 MB). It names the catalog and leaves its models out, as `"leaveOut": true` in pack.json asks;
whoever opens it is asked whether to download the catalog. With the models in it, the file would be too large to open.

## Licences

The plans and pictures here are under the licences of this repository. Everything in the catalog is CC0-1.0: models and
textures of [Poly Haven](https://polyhaven.com), materials of [ambientCG](https://ambientcg.com), a kitchen tap by Keet
(Dodecagon), a stand mixer by Swno (Blend Swap), and models made for these scenes. `LICENCES.md` in the catalog names
the author and source of every item, and so does [ATTRIBUTION.md](../../../ATTRIBUTION.md#sample-plans).
