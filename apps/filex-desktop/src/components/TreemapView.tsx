import { useMemo } from 'react';
import { formatBytes, formatPercent } from '../lib/format';
import { layoutSquarifiedTreemap } from '../lib/treemap';
import type { StorageNode } from '../types';

interface TreemapViewProps {
  nodes: StorageNode[];
  hoveredId: number | null;
  onHover: (id: number | null) => void;
  onSelectNode: (node: StorageNode) => void;
  compact?: boolean;
}

// 精密克制色阶：目录用深冷蓝/青灰梯度，文件用暖琥珀/石板灰区分，杜绝高饱和彩虹感
const DIR_PALETTE = [
  '#1C3A4E',
  '#1F445C',
  '#1A3346',
  '#234C66',
  '#1B2E3E',
  '#264053',
];

const FILE_PALETTE = [
  '#3A3022',
  '#322B24',
  '#2C2F38',
  '#3D3428',
];

export function TreemapView({
  nodes,
  hoveredId,
  onHover,
  onSelectNode,
  compact = false,
}: TreemapViewProps) {
  const width = 1000;
  const height = compact ? 260 : 520;

  const rects = useMemo(
    () => layoutSquarifiedTreemap(nodes, width, height, compact ? 28 : 48),
    [nodes, height, compact],
  );

  const hoveredNode = useMemo(
    () => nodes.find((n) => n.id === hoveredId) ?? null,
    [nodes, hoveredId],
  );

  if (rects.length === 0) {
    return (
      <div className="flex items-center justify-center h-full text-xs text-[#687385]">
        当前目录暂无可绘制的体积块
      </div>
    );
  }

  return (
    <div className="flex flex-col h-full min-h-0 bg-[#121418]">
      <div className="relative flex-1 min-h-0 w-full overflow-hidden p-2">
        <div className="relative w-full h-full rounded overflow-hidden border border-[#272B33]">
          {rects.map((rect, idx) => {
            const isDir = rect.node.kind === 'directory';
            const isHovered = rect.node.id === hoveredId;
            const palette = isDir ? DIR_PALETTE : FILE_PALETTE;
            const fill = palette[idx % palette.length];
            const leftPct = (rect.x / width) * 100;
            const topPct = (rect.y / height) * 100;
            const wPct = (rect.w / width) * 100;
            const hPct = (rect.h / height) * 100;
            const showLabel = wPct >= 9 && hPct >= 14;
            const showSize = wPct >= 12 && hPct >= 22;

            return (
              <button
                key={rect.node.id}
                type="button"
                onMouseEnter={() => onHover(rect.node.id)}
                onMouseLeave={() => onHover(null)}
                onClick={() => onSelectNode(rect.node)}
                style={{
                  left: `${leftPct}%`,
                  top: `${topPct}%`,
                  width: `${wPct}%`,
                  height: `${hPct}%`,
                  backgroundColor: fill,
                }}
                className={`absolute p-1.5 text-left overflow-hidden border transition-all cursor-pointer ${
                  isHovered
                    ? 'border-[#38BDF8] brightness-125 z-10'
                    : 'border-[#14161A] hover:border-[#38BDF8]/80'
                }`}
              >
                {showLabel && (
                  <div className="text-[11px] font-medium text-[#E6EAF0] truncate leading-tight">
                    {rect.node.name}
                  </div>
                )}
                {showSize && (
                  <div className="text-[10px] text-[#A8C5DA] tabular-nums mt-0.5 truncate">
                    {formatBytes(rect.node.size)} · {formatPercent(rect.node.share_of_parent)}
                  </div>
                )}
              </button>
            );
          })}
        </div>
      </div>

      {/* 底部紧凑悬停透视条 */}
      <div className="flex items-center justify-between px-3.5 h-7 border-t border-[#272B33]/80 bg-[#14161A] text-[11px] text-[#8A94A6] shrink-0">
        {hoveredNode ? (
          <>
            <span className="truncate text-[#E6EAF0] font-medium">
              {hoveredNode.kind === 'directory' ? '[目录] ' : '[文件] '}
              {hoveredNode.name}
            </span>
            <span className="shrink-0 ml-3 tabular-nums text-[#CBD5E1]">
              {formatBytes(hoveredNode.size)} · 占 {formatPercent(hoveredNode.share_of_parent)}
              {hoveredNode.kind === 'directory'
                ? ` · ${hoveredNode.file_count.toLocaleString()} 文件（点击钻取）`
                : '（点击定位）'}
            </span>
          </>
        ) : (
          <>
            <span>矩形面积按体积等比例绘制 · 蓝色块为文件夹，暖灰块为单文件</span>
            <span>点击目录色块可直接向下钻取</span>
          </>
        )}
      </div>
    </div>
  );
}
