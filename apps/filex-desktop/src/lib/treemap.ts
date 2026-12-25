import type { StorageNode } from '../types';

export interface TreemapRect {
  node: StorageNode;
  /** 以下坐标与宽高均以输入坐标系（例如 0..1000 x 0..1000）表示 */
  x: number;
  y: number;
  w: number;
  h: number;
}

interface SizedItem {
  node: StorageNode;
  area: number;
}

/**
 * 零依赖 Squarified Treemap（Bruls et al. 平方化矩形树图）布局算法
 *
 * 将已按体积降序排列的目录/文件节点切分为长宽比接近 1:1 的无重叠矩形，
 * 视觉上清晰呈现每个目录吃掉的磁盘比例。
 */
export function layoutSquarifiedTreemap(
  nodes: StorageNode[],
  width: number,
  height: number,
  maxBlocks = 36,
): TreemapRect[] {
  const positive = nodes.filter((n) => n.size > 0).slice(0, maxBlocks);
  const totalValue = positive.reduce((acc, n) => acc + n.size, 0);
  if (positive.length === 0 || totalValue <= 0 || width <= 0 || height <= 0) {
    return [];
  }

  const totalArea = width * height;
  const items: SizedItem[] = positive.map((node) => ({
    node,
    area: (node.size / totalValue) * totalArea,
  }));

  const rects: TreemapRect[] = [];
  let rx = 0;
  let ry = 0;
  let rw = width;
  let rh = height;
  let idx = 0;

  while (idx < items.length && rw > 0.5 && rh > 0.5) {
    const shortSide = Math.min(rw, rh);
    const row: SizedItem[] = [items[idx]];
    let rowSum = items[idx].area;
    let bestWorst = worstAspectRatio(row, rowSum, shortSide);
    idx += 1;

    while (idx < items.length) {
      const next = items[idx];
      const nextSum = rowSum + next.area;
      row.push(next);
      const nextWorst = worstAspectRatio(row, nextSum, shortSide);
      if (nextWorst <= bestWorst) {
        rowSum = nextSum;
        bestWorst = nextWorst;
        idx += 1;
      } else {
        row.pop();
        break;
      }
    }

    // 按当前剩余矩形的较短边铺设本行
    if (rw >= rh) {
      const stripW = rowSum / rh;
      let cursorY = ry;
      for (const item of row) {
        const itemH = stripW > 0 ? item.area / stripW : 0;
        rects.push({ node: item.node, x: rx, y: cursorY, w: stripW, h: itemH });
        cursorY += itemH;
      }
      rx += stripW;
      rw = Math.max(0, rw - stripW);
    } else {
      const stripH = rowSum / rw;
      let cursorX = rx;
      for (const item of row) {
        const itemW = stripH > 0 ? item.area / stripH : 0;
        rects.push({ node: item.node, x: cursorX, y: ry, w: itemW, h: stripH });
        cursorX += itemW;
      }
      ry += stripH;
      rh = Math.max(0, rh - stripH);
    }
  }

  return rects;
}

function worstAspectRatio(row: SizedItem[], rowSum: number, shortSide: number): number {
  if (row.length === 0 || rowSum <= 0 || shortSide <= 0) {
    return Number.POSITIVE_INFINITY;
  }
  const s2 = shortSide * shortSide;
  const sum2 = rowSum * rowSum;
  let maxArea = 0;
  let minArea = Number.POSITIVE_INFINITY;
  for (const item of row) {
    if (item.area > maxArea) maxArea = item.area;
    if (item.area < minArea) minArea = item.area;
  }
  if (minArea <= 0) return Number.POSITIVE_INFINITY;
  return Math.max((s2 * maxArea) / sum2, sum2 / (s2 * minArea));
}
