// Cuts the pictures for the website and the guide out of the app's UI gallery, see README.md.
import sharp from "sharp";

const gallery = "../target/ui-preview/gallery";
const app = "src/assets/app";
// Without the invisible frame that Windows adds around a window.
const whole = { left: 8, top: 0, width: 1060, height: 760 };
const form = { left: 230, top: 386, width: 836, height: 272 };
const trim = { left: 198, top: 76, width: 680, height: 477 };

await Promise.all(
  [
    ["shotlet-10-frozen-annotate", null, "../book/src/images/capture"],
    ["shotlet-1-images", whole, "../book/src/images/library"],
    ["de-shotlet-1-images", whole, `${app}/library-de`],
    ["shotlet-2-style", { left: 222, top: 76, width: 632, height: 524 }, `${app}/style-en`],
    ["de-shotlet-2-style", { left: 222, top: 76, width: 632, height: 465 }, `${app}/style-de`],
    ["shotlet-2-cut", trim, `${app}/trim-en`],
    ["de-shotlet-2-cut", trim, `${app}/trim-de`],
    ["shotlet-5-storage-s3", form, `${app}/upload-en`],
    ["de-shotlet-5-storage-s3", form, `${app}/upload-de`],
  ].map(async ([from, area, to]) => {
    const picture = sharp(`${gallery}/${from}.png`).removeAlpha();
    if (area) picture.extract(area);
    await picture.png({ compressionLevel: 9 }).toFile(`${to}.png`);
  }),
);
