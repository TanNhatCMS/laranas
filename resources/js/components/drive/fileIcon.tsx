import {
    FileExcelOutlined,
    FileImageOutlined,
    FileOutlined,
    FilePdfOutlined,
    FilePptOutlined,
    FileTextOutlined,
    FileWordOutlined,
    FileZipOutlined,
    LinkOutlined,
    SoundOutlined,
    VideoCameraOutlined,
} from '@ant-design/icons';
import type { ReactNode } from 'react';

interface IconSpec {
    icon: ReactNode;
    color: string;
}

const BY_EXTENSION: Record<string, IconSpec> = {
    pdf: { icon: <FilePdfOutlined />, color: '#ea4335' },
    doc: { icon: <FileWordOutlined />, color: '#4285f4' },
    docx: { icon: <FileWordOutlined />, color: '#4285f4' },
    xls: { icon: <FileExcelOutlined />, color: '#0f9d58' },
    xlsx: { icon: <FileExcelOutlined />, color: '#0f9d58' },
    ods: { icon: <FileExcelOutlined />, color: '#0f9d58' },
    csv: { icon: <FileExcelOutlined />, color: '#0f9d58' },
    ppt: { icon: <FilePptOutlined />, color: '#f4b400' },
    pptx: { icon: <FilePptOutlined />, color: '#f4b400' },
    odp: { icon: <FilePptOutlined />, color: '#f4b400' },
    zip: { icon: <FileZipOutlined />, color: '#5f6368' },
    rar: { icon: <FileZipOutlined />, color: '#5f6368' },
    '7z': { icon: <FileZipOutlined />, color: '#5f6368' },
};

const BY_TYPE: Record<string, IconSpec> = {
    image: { icon: <FileImageOutlined />, color: '#ea4335' },
    video: { icon: <VideoCameraOutlined />, color: '#ea4335' },
    audio: { icon: <SoundOutlined />, color: '#f4b400' },
    link: { icon: <LinkOutlined />, color: '#5f6368' },
    document: { icon: <FileTextOutlined />, color: '#4285f4' },
};

/** Coloured icon for a file: by extension first (pdf, docx, xlsx…), then by the stored `type`. */
export function FileTypeIcon({ name, type, size = 18 }: { name?: string | null; type?: string; size?: number }) {
    const extension = (name ?? '').split('.').pop()?.toLowerCase() ?? '';
    const kind = BY_EXTENSION[extension] ? extension : BY_TYPE[type ?? ''] ? (type as string) : 'file';
    const spec = BY_EXTENSION[kind] ?? BY_TYPE[kind] ?? { icon: <FileOutlined />, color: '#5f6368' };
    return (
        <span style={{ color: spec.color, fontSize: size, lineHeight: 1 }} aria-hidden="true" data-file-icon={kind}>
            {spec.icon}
        </span>
    );
}

/**
 * Short Vietnamese date as Drive shows it: `09:32` for today, `10 thg 12` this year, `11 thg 3, 2025` otherwise.
 */
export function shortDate(value: string | null | undefined, now: Date = new Date()): string {
    if (!value) return '';
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return '';
    if (date.toDateString() === now.toDateString()) {
        return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`;
    }
    const base = `${date.getDate()} thg ${date.getMonth() + 1}`;
    return date.getFullYear() === now.getFullYear() ? base : `${base}, ${date.getFullYear()}`;
}
