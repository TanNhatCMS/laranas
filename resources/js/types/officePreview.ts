/** Text content of a Word, Excel or PowerPoint file, read on the server (`POST /api/v1/file/office-preview`). */
export interface OfficeRun {
    text: string;
    bold?: boolean;
    italic?: boolean;
    underline?: boolean;
}

export type OfficeBlock =
    | { type: 'paragraph'; heading?: number; list?: boolean; runs: OfficeRun[] }
    | { type: 'table'; rows: string[][] };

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
}

export type OfficePreviewData =
    | { kind: 'document'; blocks: OfficeBlock[]; truncated: boolean }
    | { kind: 'spreadsheet'; sheets: OfficeSheet[]; truncated: boolean }
    | { kind: 'presentation'; slides: OfficeSlide[]; truncated: boolean };
