import type { Layout, VillageObject } from "./engine";
import objects from "./objectsResearch.json";

/**
 * Research Town's map. The town is one painting (public/village/research/town.webp); the objects are
 * pieces cut out of that same painting, drawn over it in place so people can walk behind them.
 * The shapes below only say where one can walk. The town lies east of DevTown on the other side of
 * the river, and the bridges on its west edge line up with the ones on DevTown's east edge.
 */
export const layoutResearch: Layout = {
  w: 1536,
  h: 1024,
  backdrop: "research/town.webp",
  animals: "pets.png",
  objects: objects as unknown as VillageObject[],
  sails: { on: "research/windmill", file: "research/sails.png", size: 188, x: 368.8, y: 191.9 },
  // one paved area; the garden blocks leave the streets and the plaza free
  roads: [[104, 185, 1432, 715]],
  beds: [
    [40, -80, 464, 430, 60],
    [460, -80, 1200, 270, 24],
    [585, 60, 362, 400, 56],
    [1006, 60, 212, 385, 56],
    [1278, 236, 340, 224, 56],
    [110, 395, 312, 258, 56],
    [455, 478, 220, 175, 44],
    [885, 478, 208, 176, 44],
    [1145, 505, 460, 150, 48],
    [60, 702, 535, 330, 60],
    [978, 702, 640, 330, 60],
    [590, 892, 390, 60, 1],
  ],
  lanes: [
    [160, 868, 440, 28],
    [978, 868, 400, 28],
    [742, 880, 74, 144],
  ],
  water: [
    [
      [0, 190], [95, 195], [108, 240], [105, 300], [96, 330], [96, 420], [74, 480], [98, 512], [105, 576], [104, 640], [95, 704], [105, 768], [105, 832], [100, 868], [122, 905], [142, 932],
      [190, 940], [290, 944], [400, 946], [512, 938], [690, 934], [822, 936], [940, 936], [1024, 942], [1100, 944], [1230, 938], [1350, 940], [1460, 946], [1536, 946],
      [1536, 985], [1024, 985], [822, 985], [734, 985], [512, 985], [190, 985], [140, 1000], [120, 1024], [0, 1024],
    ],
    [[1272, 795], [1292, 758], [1312, 748], [1355, 750], [1385, 770], [1412, 795], [1400, 815], [1365, 838], [1330, 842], [1275, 815]],
  ],
  cliffs: [[0, 0, 110, 196]],
  bridges: [
    { x: 0, y: 334, w: 116, h: 60, dir: "h" },
    { x: 0, y: 638, w: 116, h: 62, dir: "h" },
    { x: 740, y: 900, w: 78, h: 124, dir: "stone" },
  ],
  exits: [
    { to: "dev", x: 0, w: 28, y: 320, h: 390, arriveX: 1488, side: "left" },
    // south over the stone bridge
    { to: "capital", x: 730, y: 1000, w: 98, h: 24, arriveX: 328, arriveY: 905, at: { x: 779, y: 1012 }, sign: { x: 915, y: 1003 }, side: "down" },
  ],
};
