import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import OfficeViewer from '@/components/OfficeViewer';

afterEach(cleanup);

describe('OfficeViewer', () => {
    it('renders a document with headings, formatting, lists and tables', () => {
        render(
            <OfficeViewer
                name="bao-cao.docx"
                preview={{
                    kind: 'document',
                    truncated: false,
                    blocks: [
                        { type: 'paragraph', heading: 2, runs: [{ text: 'Phần hai' }] },
                        { type: 'paragraph', runs: [{ text: 'Chữ ' }, { text: 'đậm', bold: true }] },
                        { type: 'paragraph', list: true, runs: [{ text: 'Mục 1' }] },
                        { type: 'paragraph', list: true, runs: [{ text: 'Mục 2' }] },
                        { type: 'table', rows: [['A', 'B']] },
                    ],
                }}
            />,
        );
        expect(screen.getByRole('heading', { name: 'Phần hai' }).tagName).toBe('H3');
        expect(screen.getByText('đậm').className).toContain('font-bold');
        const lists = screen.getAllByRole('list');
        expect(lists).toHaveLength(1);
        expect(
            within(lists[0])
                .getAllByRole('listitem')
                .map((li) => li.textContent),
        ).toEqual(['Mục 1', 'Mục 2']);
        expect(screen.getByRole('cell', { name: 'B' })).toBeTruthy();
        expect(screen.queryByText(/dài hơn phần đang hiện/)).toBeNull();
    });

    it('renders spreadsheet tabs with column letters and row numbers', () => {
        render(
            <OfficeViewer
                name="luong.xlsx"
                preview={{
                    kind: 'spreadsheet',
                    truncated: true,
                    sheets: [
                        { name: 'Tháng 11', rows: [['Tên', 'Lương']], truncated: false },
                        { name: 'Tháng 12', rows: [['An', '15000000']], truncated: true },
                    ],
                }}
            />,
        );
        expect(screen.getByRole('columnheader', { name: 'B' })).toBeTruthy();
        expect(screen.getByRole('rowheader', { name: '1' })).toBeTruthy();
        expect(screen.getByRole('cell', { name: 'Lương' })).toBeTruthy();
        expect(screen.getByText(/Tập tin dài hơn phần đang hiện/)).toBeTruthy();

        fireEvent.click(screen.getByRole('tab', { name: 'Tháng 12' }));
        expect(screen.getByRole('tab', { name: 'Tháng 12' }).getAttribute('aria-selected')).toBe('true');
        expect(screen.getByRole('cell', { name: '15000000' })).toBeTruthy();
        expect(screen.queryByRole('cell', { name: 'Lương' })).toBeNull();
        expect(screen.getByText('Trang tính dài hơn phần đang hiện.')).toBeTruthy();
    });

    it('renders each slide with its title and text', () => {
        render(
            <OfficeViewer
                name="ke-hoach.pptx"
                preview={{
                    kind: 'presentation',
                    truncated: false,
                    slides: [
                        { number: 1, title: 'Kế hoạch 2027', paragraphs: ['Mục tiêu'] },
                        { number: 2, paragraphs: [] },
                    ],
                }}
            />,
        );
        const first = screen.getByRole('listitem', { name: 'Trang chiếu 1' });
        expect(within(first).getByRole('heading', { name: 'Kế hoạch 2027' })).toBeTruthy();
        expect(within(first).getByText('Mục tiêu')).toBeTruthy();
        expect(
            within(screen.getByRole('listitem', { name: 'Trang chiếu 2' })).getByText('Trang không có chữ.'),
        ).toBeTruthy();
    });

    it('renders user text as text, not markup', () => {
        render(
            <OfficeViewer
                name="x.docx"
                preview={{
                    kind: 'document',
                    truncated: false,
                    blocks: [{ type: 'paragraph', runs: [{ text: '<img src=x onerror=alert(1)>' }] }],
                }}
            />,
        );
        expect(screen.getByText('<img src=x onerror=alert(1)>')).toBeTruthy();
        expect(document.querySelector('img')).toBeNull();
    });

    it('shows embedded pictures, code blocks and plain text', () => {
        render(
            <OfficeViewer
                name="ghi-chu.md"
                preview={{
                    kind: 'document',
                    truncated: false,
                    blocks: [
                        { type: 'image', src: 'data:image/png;base64,AAAA' },
                        { type: 'code', text: 'let x = 1;' },
                    ],
                }}
            />,
        );
        expect(screen.getByRole('img', { name: 'Hình trong tài liệu' }).getAttribute('src')).toBe(
            'data:image/png;base64,AAAA',
        );
        expect(screen.getByText('let x = 1;').tagName).toBe('PRE');
        cleanup();

        render(<OfficeViewer name="log.txt" preview={{ kind: 'text', truncated: false, text: 'dòng 1\ndòng 2' }} />);
        expect(screen.getByText(/dòng 1/).tagName).toBe('PRE');
        cleanup();

        render(
            <OfficeViewer
                name="anh.pptx"
                preview={{
                    kind: 'presentation',
                    truncated: false,
                    slides: [{ number: 1, paragraphs: [], images: ['data:image/png;base64,BBBB'] }],
                }}
            />,
        );
        expect(screen.getByRole('img', { name: 'Hình 1 trên trang chiếu 1' })).toBeTruthy();
        expect(screen.queryByText('Trang không có chữ.')).toBeNull();
    });
});
