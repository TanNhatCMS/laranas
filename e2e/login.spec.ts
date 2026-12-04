import { expect, test } from '@playwright/test';

const username = process.env.E2E_USERNAME;
const password = process.env.E2E_PASSWORD;

test.describe('Đăng nhập', () => {
    test('hiển thị form đăng nhập', async ({ page }) => {
        await page.goto('/login');
        await expect(page.getByRole('heading', { name: 'Đăng nhập' })).toBeVisible();
        await expect(page.getByLabel('Tên đăng nhập')).toBeVisible();
        await expect(page.getByLabel('Mật khẩu')).toBeVisible();
    });

    test('nút Hiện/Ẩn đổi kiểu ô mật khẩu', async ({ page }) => {
        await page.goto('/login');
        const input = page.locator('#password');
        await expect(input).toHaveAttribute('type', 'password');
        await page.getByRole('button', { name: 'Hiện' }).click();
        await expect(input).toHaveAttribute('type', 'text');
        await page.getByRole('button', { name: 'Ẩn' }).click();
        await expect(input).toHaveAttribute('type', 'password');
    });

    test('sai mật khẩu hiện thông báo lỗi và ở lại trang login', async ({ page }) => {
        await page.goto('/login');
        await page.getByLabel('Tên đăng nhập').fill('khong-ton-tai');
        await page.locator('#password').fill('sai-mat-khau');
        await page.getByRole('button', { name: 'Đăng nhập' }).click();
        await expect(page.locator('p.text-red-600')).toBeVisible();
        await expect(page).toHaveURL(/\/login$/);
    });

    test('đăng nhập đúng chuyển về trang chủ', async ({ page }) => {
        test.skip(!username || !password, 'Cần E2E_USERNAME và E2E_PASSWORD');
        await page.goto('/login');
        await page.getByLabel('Tên đăng nhập').fill(username!);
        await page.locator('#password').fill(password!);
        await page.getByRole('button', { name: 'Đăng nhập' }).click();
        await expect(page).not.toHaveURL(/\/login/);
    });
});
