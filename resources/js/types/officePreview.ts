/**
 * Content of a Word, Excel, PowerPoint, text, CSV or Markdown file, read on the server
 * (`POST /api/v1/file/office-preview`, `POST /api/v1/share/preview`).
 */
export interface OfficeRun {
    text: string;
    bold?: boolean;
    italic?: boolean;
    underline?: boolean;
}

export type OfficeBlock =
    | { type: 'paragraph'; heading?: number; list?: boolean; runs: OfficeRun[] }
    | { type: 'table'; rows: string[][] }
    /** Picture embedded in the file, as a `data:image/...` URI. */
    | { type: 'image'; src: string }
    /** Markdown code block. */
    | { type: 'code'; text: string };

export interface OfficeSheet {
    name: string;
    /** Full grid from cell A1; empty cells are empty strings. */
    rows: string[][];
    truncated: boolean;
}

export interface OfficeSlide {
    number: number;
    title?: string;
    paragraphs: string[];
    /** Pictures on the slide, as `data:image/...` URIs. */
    images?: string[];
}

export type OfficePreviewData =
    | { kind: 'document'; blocks: OfficeBlock[]; truncated: boolean }
    | { kind: 'spreadsheet'; sheets: OfficeSheet[]; truncated: boolean }
    | { kind: 'presentation'; slides: OfficeSlide[]; truncated: boolean }
    | { kind: 'text'; text: string; truncated: boolean };
