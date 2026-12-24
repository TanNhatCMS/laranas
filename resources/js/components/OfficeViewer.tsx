import { useState } from 'react';
import { columnLabel } from '../lib/officePreview';
import type { OfficeBlock, OfficePreviewData, OfficeRun, OfficeSheet, OfficeSlide } from '../types/officePreview';

interface OfficeViewerProps {
    preview: OfficePreviewData;
    /** File name, used to label the content. */
    name: string;
}

const HEADING_CLASS: Record<number, string> = {
    1: 'text-2xl font-bold',
    2: 'text-xl font-bold',
    3: 'text-lg font-semibold',
    4: 'text-base font-semibold',
    5: 'text-sm font-semibold',
    6: 'text-sm font-semibold text-gray-600',
};

function runClass(run: OfficeRun): string | undefined {
    const classes = [run.bold && 'font-bold', run.italic && 'italic', run.underline && 'underline'].filter(Boolean);
    return classes.length > 0 ? classes.join(' ') : undefined;
}

function Runs({ runs }: { runs: OfficeRun[] }) {
    return (
        <>
            {runs.map((run, i) => (
                <span key={i} className={runClass(run)}>
                    {run.text}
                </span>
            ))}
        </>
    );
}

function Heading({ level, runs }: { level: number; runs: OfficeRun[] }) {
    const className = `${HEADING_CLASS[level] ?? HEADING_CLASS[6]} whitespace-pre-wrap text-gray-900`;
    const content = <Runs runs={runs} />;
    switch (level) {
        case 1:
            return <h2 className={className}>{content}</h2>;
        case 2:
            return <h3 className={className}>{content}</h3>;
        case 3:
            return <h4 className={className}>{content}</h4>;
        case 4:
            return <h5 className={className}>{content}</h5>;
        default:
            return <h6 className={className}>{content}</h6>;
    }
}

function Table({ rows }: { rows: string[][] }) {
    return (
        <div className="overflow-x-auto">
            <table className="border-collapse text-sm">
                <tbody>
                    {rows.map((row, r) => (
                        <tr key={r}>
                            {row.map((cell, c) => (
                                <td key={c} className="whitespace-pre-wrap border border-gray-300 px-2 py-1 align-top">
                                    {cell}
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** Groups consecutive list paragraphs so each group renders as one `<ul>`. */
function groupBlocks(blocks: OfficeBlock[]): (OfficeBlock | OfficeBlock[])[] {
    const groups: (OfficeBlock | OfficeBlock[])[] = [];
    for (const block of blocks) {
        const last = groups[groups.length - 1];
        if (block.type === 'paragraph' && block.list) {
            if (Array.isArray(last)) last.push(block);
            else groups.push([block]);
        } else {
            groups.push(block);
        }
    }
    return groups;
}

function DocumentView({ blocks }: { blocks: OfficeBlock[] }) {
    if (blocks.length === 0) return <p className="text-sm text-gray-500">Tài liệu không có nội dung chữ.</p>;
    return (
        <div className="flex flex-col gap-3 text-sm leading-relaxed text-gray-800">
            {groupBlocks(blocks).map((group, i) => {
                if (Array.isArray(group)) {
                    return (
                        <ul key={i} className="list-disc pl-6">
                            {group.map((item, j) =>
                                item.type === 'paragraph' ? (
                                    <li key={j} className="whitespace-pre-wrap">
                                        <Runs runs={item.runs} />
                                    </li>
                                ) : null,
                            )}
                        </ul>
                    );
                }
                if (group.type === 'table') return <Table key={i} rows={group.rows} />;
                if (group.type === 'image') {
                    return <img key={i} src={group.src} alt="Hình trong tài liệu" className="max-w-full self-start" />;
                }
                if (group.type === 'code') {
                    return (
                        <pre
                            key={i}
                            className="overflow-x-auto rounded bg-gray-100 p-3 font-mono text-xs text-gray-800"
                        >
                            {group.text}
                        </pre>
                    );
                }
                if (group.heading) return <Heading key={i} level={group.heading} runs={group.runs} />;
                return (
                    <p key={i} className="whitespace-pre-wrap">
                        <Runs runs={group.runs} />
                    </p>
                );
            })}
        </div>
    );
}

function SheetGrid({ sheet }: { sheet: OfficeSheet }) {
    if (sheet.rows.length === 0) return <p className="text-sm text-gray-500">Trang tính trống.</p>;
    const columns = sheet.rows[0]?.length ?? 0;
    return (
        <div className="max-h-[65vh] overflow-auto">
            <table className="border-collapse text-sm">
                <thead>
                    <tr>
                        <th scope="col" className="sticky top-0 border border-gray-300 bg-gray-100 px-2 py-1" />
                        {Array.from({ length: columns }, (_, c) => (
                            <th
                                key={c}
                                scope="col"
                                className="sticky top-0 border border-gray-300 bg-gray-100 px-2 py-1 font-medium text-gray-600"
                            >
                                {columnLabel(c)}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {sheet.rows.map((row, r) => (
                        <tr key={r}>
                            <th
                                scope="row"
                                className="border border-gray-300 bg-gray-100 px-2 py-1 font-medium text-gray-600"
                            >
                                {r + 1}
                            </th>
                            {row.map((cell, c) => (
                                <td key={c} className="whitespace-pre-wrap border border-gray-300 px-2 py-1 align-top">
                                    {cell}
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>
            {sheet.truncated && <p className="mt-2 text-xs text-gray-500">Trang tính dài hơn phần đang hiện.</p>}
        </div>
    );
}

function SpreadsheetView({ sheets }: { sheets: OfficeSheet[] }) {
    const [active, setActive] = useState(0);
    if (sheets.length === 0) return <p className="text-sm text-gray-500">Tệp không có trang tính nào.</p>;
    const current = sheets[Math.min(active, sheets.length - 1)];
    return (
        <div className="flex flex-col gap-2">
            {sheets.length > 1 && (
                <div role="tablist" aria-label="Trang tính" className="flex flex-wrap gap-1">
                    {sheets.map((sheet, i) => (
                        <button
                            key={i}
                            type="button"
                            role="tab"
                            aria-selected={i === active}
                            className={`rounded border px-3 py-1 text-sm ${
                                i === active ? 'border-blue-600 bg-blue-50 text-blue-700' : 'border-gray-300'
                            }`}
                            onClick={() => setActive(i)}
                        >
                            {sheet.name}
                        </button>
                    ))}
                </div>
            )}
            <div role="tabpanel" aria-label={current.name}>
                <SheetGrid sheet={current} />
            </div>
        </div>
    );
}

function PresentationView({ slides }: { slides: OfficeSlide[] }) {
    if (slides.length === 0) return <p className="text-sm text-gray-500">Bản trình chiếu không có trang nào.</p>;
    return (
        <ol className="flex flex-col gap-3">
            {slides.map((slide) => (
                <li
                    key={slide.number}
                    aria-label={`Trang chiếu ${slide.number}`}
                    className="rounded border border-gray-300 bg-white p-4 shadow-sm"
                >
                    <p className="text-xs text-gray-500">
                        Trang chiếu {slide.number} / {slides.length}
                    </p>
                    {slide.title && <h3 className="mt-1 text-lg font-semibold text-gray-900">{slide.title}</h3>}
                    {slide.images && slide.images.length > 0 && (
                        <div className="mt-2 flex flex-wrap gap-2">
                            {slide.images.map((src, i) => (
                                <img
                                    key={i}
                                    src={src}
                                    alt={`Hình ${i + 1} trên trang chiếu ${slide.number}`}
                                    className="max-h-64 max-w-full rounded border border-gray-200"
                                />
                            ))}
                        </div>
                    )}
                    {slide.paragraphs.length > 0 ? (
                        <ul className="mt-2 list-disc pl-6 text-sm text-gray-800">
                            {slide.paragraphs.map((text, i) => (
                                <li key={i} className="whitespace-pre-wrap">
                                    {text}
                                </li>
                            ))}
                        </ul>
                    ) : (
                        !slide.title &&
                        !slide.images?.length && <p className="mt-2 text-sm text-gray-500">Trang không có chữ.</p>
                    )}
                </li>
            ))}
        </ol>
    );
}

/** Content of a Word, Excel, PowerPoint, text, CSV or Markdown file; layout and colours are not kept. */
export default function OfficeViewer({ preview, name }: OfficeViewerProps) {
    return (
        <div data-testid="office-viewer" aria-label={`Nội dung ${name}`} className="flex w-full flex-col gap-3">
            <p className="text-xs text-gray-500">
                {preview.kind === 'text'
                    ? 'Bản xem trước hiện nội dung chữ của tập tin.'
                    : 'Bản xem trước hiện chữ và hình của tập tin, không giữ bố cục và màu gốc.'}
                {preview.truncated && ' Tập tin dài hơn phần đang hiện, hãy tải xuống để xem đầy đủ.'}
            </p>
            <div className="max-h-[75vh] overflow-auto rounded bg-white p-4">
                {preview.kind === 'document' && <DocumentView blocks={preview.blocks} />}
                {preview.kind === 'spreadsheet' && <SpreadsheetView sheets={preview.sheets} />}
                {preview.kind === 'presentation' && <PresentationView slides={preview.slides} />}
                {preview.kind === 'text' && (
                    <pre className="whitespace-pre-wrap break-words font-mono text-xs leading-relaxed text-gray-800">
                        {preview.text}
                    </pre>
                )}
            </div>
        </div>
    );
}
