# Sample plans

Two houses and a kitchen, each built and rendered by arch3d from a plain list of commands. The program contains the
plans: they are on the start page and under **File > Sample Plans...**, and a click opens one as a new drawing.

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

For the command line, `cadcraft-cli run --download-packs` with the files below gets it too. By hand: [pack.json](pack.json)
has its address, size and checksum; unpack it and run `library.install {"path": "arch3d-samples"}`.

## Build and render

This makes the picture above. It needs a graphics card that the path tracer can use:

```sh
cargo run --release -p cadcraft-cli -- run --metric \
  --cmd-file docs/arch3d/samples/craftsman/house.json \
  --cmd-file docs/arch3d/samples/craftsman/dusk.json \
  --cmd 'render {"path": "craftsman-dusk.png", "camera": "Main", "size": [1600, 900], "final": "path", "spp": 384, "bounces": 6, "denoise": "learned"}'
```

The sun, the exposure, the film and the lens are in the plan's camera `Main`. The other pictures differ in the files
and in `spp`, the samples for each pixel:

| Picture | Files | `spp` | GeForce RTX 5080 | GeForce RTX 5070 |
|---|---|---|---|---|
| Craftsman house at dusk | `craftsman/house.json`, `craftsman/dusk.json` | 384 | 80 s | 155 s |
| Craftsman house by day | `craftsman/house.json`, `craftsman/day.json` | 256 | 50 s | 91 s |
| Modern house by day | `modern/house.json`, `modern/day.json` | 128 | 41 s | 65 s |
| Modern house at dusk | `modern/house.json`, `modern/dusk.json` | 128 | 33 s | 71 s |
| Kitchen | `kitchen/kitchen.json` | 512 | 164 s | 282 s |

The times run from the start of the program to the finished picture. A render took up to 3.5 GB of the card's memory and
up to 7 GB of the computer's. For a quick look, set `spp` to 16, or leave out `final`, `spp`, `bounces` and `denoise`
for the raster view.

To open a house in the window instead, use the sample plans of the start page, or add `--save craftsman.dxf` in place of
the `render` command.

## Licences

The plans and pictures here are under the licences of this repository. Everything in the package is CC0-1.0: models and
textures of [Poly Haven](https://polyhaven.com), materials of [ambientCG](https://ambientcg.com), a kitchen tap by Keet
(Dodecagon), a stand mixer by Swno (Blend Swap), and models made for these scenes. `LICENCES.md` in the package names
the author and source of every item, and so does [ATTRIBUTION.md](../../../ATTRIBUTION.md#sample-plans).
