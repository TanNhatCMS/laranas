import { useState } from 'react';
import { DRAG_MIME } from './mainListTypes';
import type { BreadcrumbSegment, DropTarget, ItemKey } from './browserTypes';

interface BreadcrumbProps {
    segments: BreadcrumbSegment[];
    onNavigate: (folderId: number | null) => void;
    /** Segments are drop targets (Requirement 18.15). */
    onDropItems?: (draggedKeys: readonly ItemKey[], target: DropTarget) => void;
}

export default function Breadcrumb({ segments, onNavigate, onDropItems }: BreadcrumbProps) {
    const [hover, setHover] = useState<number | null>(null);
    return (
        <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1 text-sm">
            {segments.map((seg, i) => {
                const last = i === segments.length - 1;
                const dropId = seg.folderId;
                const droppable = onDropItems !== undefined && dropId !== null;
                return (
                    <span key={`${seg.folderId ?? 'root'}`} className="flex items-center gap-1">
                        {i > 0 && (
                            <span aria-hidden="true" className="text-gray-400">
                                /
                            </span>
                        )}
                        <button
                            type="button"
                            aria-current={last ? 'page' : undefined}
                            className={`rounded px-1.5 py-0.5 ${last ? 'font-semibold text-gray-900' : 'text-blue-600 hover:bg-gray-100'} ${hover === i ? 'bg-blue-100 ring-1 ring-blue-400' : ''}`}
                            onClick={() => onNavigate(seg.folderId)}
                            onDragOver={
                                droppable
                                    ? (e) => {
                                          e.preventDefault();
                                          setHover(i);
                                      }
                                    : undefined
                            }
                            onDragLeave={droppable ? () => setHover(null) : undefined}
                            onDrop={
                                droppable
                                    ? (e) => {
                                          e.preventDefault();
                                          setHover(null);
                                          const raw = e.dataTransfer.getData(DRAG_MIME);
                                          if (!raw) return;
                                          try {
                                              onDropItems(JSON.parse(raw) as ItemKey[], { folderId: dropId });
                                          } catch {
                                              /* ignore malformed drag payload */
                                          }
                                      }
                                    : undefined
                            }
                        >
                            {seg.name}
                        </button>
                    </span>
                );
            })}
        </nav>
    );
}
