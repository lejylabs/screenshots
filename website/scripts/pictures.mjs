// Cuts the pictures for the website and the guide out of the app's UI gallery, see README.md.
import sharp from "sharp";

const gallery = "../target/ui-preview/gallery";
const app = "src/assets/app";
// Without the invisible frame that Windows adds around a window.
const whole = { left: 8, top: 0, width: 1060, height: 760 };
const screen = { left: 8, top: 0, width: 1280, height: 720 };
const form = { left: 226, top: 433, width: 748, height: 270 };
const trim = { left: 198, top: 76, width: 680, height: 477 };

await Promise.all(
  [
    ["shotlet-10-frozen-annotate", screen, "../book/src/images/capture"],
    ["shotlet-1-images", whole, "../book/src/images/library"],
    ["shotlet-2-style", { left: 222, top: 76, width: 632, height: 524 }, `${app}/style`],
    ["shotlet-2-cut", trim, `${app}/trim`],
    ["shotlet-5-storage-s3", form, `${app}/upload`],
  ].map(async ([from, area, to]) => {
    const picture = sharp(`${gallery}/${from}.png`).removeAlpha();
    if (area) picture.extract(area);
    await picture.png({ compressionLevel: 9 }).toFile(`${to}.png`);
  }),
);
