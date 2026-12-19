# Requirements Document

## Introduction

Tài liệu này đặc tả giao diện hai trang tổng quan `/admin` và `/manager` của LaraNAS (`e:\workspace\projects\laranas`), ứng dụng Laravel for Rust với frontend Inertia v3 + React + TypeScript + Tailwind.

Hiện trạng đã kiểm tra trong mã nguồn:

- Chưa có route trang `GET /admin` hoặc `GET /manager`. Các trang con đã tồn tại: `/admin/users`, `/admin/login-attempts`, `/admin/health`, `/admin/disks` (Admin) và `/manager/share-links`, `/manager/login-attempts` (Manager). Trang cũ `/user-manager` vẫn dành cho Admin.
- Vai trò toàn cục: `admin`, `manager`; Member là người dùng không có role toàn cục. Route trang dùng `Authenticate` và kiểm tra vai trò trong handler (khách chuyển hướng `/login`, thiếu vai trò chuyển hướng `/`). Route API nằm dưới `/api/v1/admin/*` (`require_admin`) và `/api/v1/manager/*` (`require_manager_or_admin`). Bản đồ route nằm trong `src/routes/areas.rs`.
- API sẵn có cho Admin: `POST /api/v1/admin/dashboard`, `/admin/list-user`, `/admin/disks`, `/admin/disks/usage`, `/admin/shared-drives/list`, `/admin/audit-log`, `GET /api/v1/admin/login-attempts`, `GET /api/v1/admin/users`. API sẵn có cho Manager: `GET /api/v1/manager/share-links`, `GET /api/v1/manager/login-attempts` (chỉ đọc).
- Frontend: trang đặt trong `resources/js/pages/admin/` và `resources/js/pages/manager/`; component dùng chung gồm `TopMenu`, `MobileNav` (`ROUTE_LINKS`, `canSee`), `AreaListing`, `StorageMeter`, `Spinner`, `EmptyState`. Giao diện tiếng Việt, gọi API qua `resources/js/lib/api.ts` với envelope `{success, message?, data?}`.

Yêu cầu bổ sung: giao diện hai trang tổng quan dùng thư viện Ant Design (`antd`). Kiểm tra `package.json` cho thấy `antd` chưa được cài; React đang dùng là `^19.3.0`, nên phải chọn phiên bản `antd` hỗ trợ React 19. Frontend hiện dùng Tailwind CSS v4 (`@tailwindcss/vite`), nên phải xử lý việc hai hệ style cùng tồn tại.

Phạm vi: chỉ giao diện hai trang tổng quan và điều hướng giữa chúng với các trang con hiện có. Spec này không thay đổi nghiệp vụ, quyền hay API của các trang con. Mọi số liệu lấy từ API sẵn có; API mới chỉ được thêm khi không có API nào cung cấp số liệu cần hiển thị (xác định ở giai đoạn thiết kế).

## Glossary

- **LaraNAS**: Ứng dụng Rust trong `e:\workspace\projects\laranas`.
- **Admin_Page**: Trang tổng quan tại `GET /admin`, dành cho Admin.
- **Manager_Page**: Trang tổng quan tại `GET /manager`, dành cho Manager và Admin.
- **Page_Guard**: Cơ chế kiểm tra phiên đăng nhập và vai trò của route trang (`Authenticate` cộng kiểm tra vai trò trong handler).
- **Admin**: Người dùng có role toàn cục `admin`.
- **Manager**: Người dùng có role toàn cục `manager` và không có role `admin`.
- **Member**: Người dùng đăng nhập không có role toàn cục `admin` hoặc `manager`.
- **Section_Nav**: Thanh điều hướng của một Area_Page, liệt kê các trang con mà vai trò hiện tại được phép vào.
- **Summary_Card**: Thẻ hiển thị một số liệu tổng quan (nhãn, giá trị, liên kết tới trang chi tiết).
- **Panel**: Khối nội dung trong trang tổng quan hiển thị danh sách ngắn hoặc biểu đồ, kèm liên kết "Xem tất cả".
- **Envelope**: Định dạng phản hồi API `{success, message?, data?}`.
- **Breakpoint_Mobile**: Chiều rộng viewport dưới 768 px.
- **Admin_Subpage**: Một trong `/admin/users`, `/admin/login-attempts`, `/admin/health`, `/admin/disks`.
- **Manager_Subpage**: Một trong `/manager/share-links`, `/manager/login-attempts`.
- **Ant_Design**: Thư viện giao diện `antd` (React) dùng cho Admin_Page và Manager_Page.
- **Antd_Provider**: Component bao ngoài gồm `ConfigProvider` của Ant_Design, cấu hình locale và theme cho Admin_Page và Manager_Page.
- **Antd_Locale**: Gói ngôn ngữ `vi_VN` của Ant_Design (`antd/locale/vi_VN`).
- **Theme_Token**: Giá trị cấu hình theme của Ant_Design (màu chính, bo góc, font) truyền qua `ConfigProvider`.

## Requirements

### Requirement 1: Admin overview page

**User Story:** As an Admin, I want a `/admin` overview page, so that I can see the state of the system and reach every admin function from one place.

#### Acceptance Criteria

1. WHEN an Admin requests `GET /admin`, THE Admin_Page SHALL render within the shared application layout containing `TopMenu`.
2. WHEN a guest requests `GET /admin`, THE Page_Guard SHALL redirect the guest to `/login`.
3. IF a signed-in Manager or Member requests `GET /admin`, THEN THE Page_Guard SHALL redirect the user to `/`.
4. THE Admin_Page SHALL display the page title "Quản trị hệ thống".
5. THE Admin_Page SHALL display a Section_Nav containing links to `/admin/users`, `/admin/login-attempts`, `/admin/health`, `/admin/disks`, `/manager/share-links` and `/manager`.
6. WHEN the Admin selects a link in the Section_Nav, THE Admin_Page SHALL navigate to the target page through Inertia without a full page reload.

### Requirement 2: Admin summary cards

**User Story:** As an Admin, I want summary cards on `/admin`, so that I can read the key system numbers at a glance.

#### Acceptance Criteria

1. THE Admin_Page SHALL display Summary_Cards for: total users, total files, total storage used, number of Storage_Disks by Disk_Health state, and number of failed login attempts in the last 24 hours.
2. WHEN the Admin_Page loads, THE Admin_Page SHALL request the Summary_Card values from existing Admin API endpoints.
3. WHILE a Summary_Card value is loading, THE Admin_Page SHALL display an Ant_Design `Skeleton` placeholder in that card.
4. IF a request for a Summary_Card value fails, THEN THE Admin_Page SHALL display the Envelope `message` inside that card and keep the other cards visible.
5. WHEN the Admin selects a Summary_Card, THE Admin_Page SHALL navigate to the Admin_Subpage that holds the detail for that number.
6. THE Admin_Page SHALL format byte values in binary units (KiB, MiB, GiB, TiB) with one decimal place.
7. THE Admin_Page SHALL format counts with the `vi-VN` thousands separator.

### Requirement 3: Admin panels

**User Story:** As an Admin, I want Panels with recent activity and disk status on `/admin`, so that I can spot problems without opening each subpage.

#### Acceptance Criteria

1. THE Admin_Page SHALL display a Panel listing the 5 most recent failed login attempts with user identifier, time and IP address, and a "Xem tất cả" link to `/admin/login-attempts`.
2. THE Admin_Page SHALL display a Panel listing each Storage_Disk with name, Disk_Health state and a `StorageMeter` showing used versus total bytes, and a "Xem tất cả" link to `/admin/disks`.
3. THE Admin_Page SHALL display a Panel listing the 5 most recently registered users with name, email and registration time, and a "Xem tất cả" link to `/admin/users`.
4. WHEN a Panel has no rows, THE Admin_Page SHALL display the Ant_Design `Empty` component with the text "Không có dữ liệu."
5. IF a Storage_Disk has Disk_Health `offline` or `degraded`, THEN THE Admin_Page SHALL mark that disk row with a text label and an icon, not by color alone.
6. WHEN the Admin selects a "Làm mới" button, THE Admin_Page SHALL reload all Summary_Cards and Panels.

### Requirement 4: Manager overview page

**User Story:** As a Manager, I want a `/manager` overview page, so that I can monitor share links and login attempts in one place.

#### Acceptance Criteria

1. WHEN a Manager or an Admin requests `GET /manager`, THE Manager_Page SHALL render within the shared application layout containing `TopMenu`.
2. WHEN a guest requests `GET /manager`, THE Page_Guard SHALL redirect the guest to `/login`.
3. IF a signed-in Member requests `GET /manager`, THEN THE Page_Guard SHALL redirect the user to `/`.
4. THE Manager_Page SHALL display the page title "Quản lý".
5. THE Manager_Page SHALL display a Section_Nav containing links to `/manager/share-links` and `/manager/login-attempts`.
6. WHERE the signed-in user is an Admin, THE Manager_Page SHALL add a link to `/admin` in the Section_Nav.

### Requirement 5: Manager summary cards and panels

**User Story:** As a Manager, I want read-only summary cards and Panels on `/manager`, so that I can see current sharing and login activity.

#### Acceptance Criteria

1. THE Manager_Page SHALL display Summary_Cards for: number of active share links, number of share links expiring within 7 days, and number of failed login attempts in the last 24 hours.
2. THE Manager_Page SHALL display a Panel listing the 5 most recently created share links with file name, owner, expiry time and a "Xem tất cả" link to `/manager/share-links`.
3. THE Manager_Page SHALL display a Panel listing the 5 most recent login attempts with user identifier, result, time and IP address, and a "Xem tất cả" link to `/manager/login-attempts`.
4. THE Manager_Page SHALL load all values from the `/api/v1/manager/*` endpoints.
5. THE Manager_Page SHALL present all data as read-only and contain no control that creates, edits, revokes or deletes a record.
6. IF a request for a Summary_Card or Panel fails, THEN THE Manager_Page SHALL display the Envelope `message` in that element and keep the other elements visible.
7. WHEN a Panel has no rows, THE Manager_Page SHALL display the Ant_Design `Empty` component with the text "Không có dữ liệu."

### Requirement 6: Role-based menu links

**User Story:** As a signed-in user, I want the top menu to show links to the pages my role allows, so that I can reach `/admin` and `/manager` without typing the address.

#### Acceptance Criteria

1. WHERE the signed-in user is an Admin, THE TopMenu SHALL display a link "Quản trị" to `/admin`.
2. WHERE the signed-in user is a Manager or an Admin, THE TopMenu SHALL display a link "Quản lý" to `/manager`.
3. WHILE the signed-in user is a Member, THE TopMenu SHALL omit the links to `/admin` and `/manager`.
4. WHILE the current URL starts with `/admin`, THE TopMenu SHALL mark the "Quản trị" link as the current page with `aria-current="page"`.
5. WHILE the current URL starts with `/manager`, THE TopMenu SHALL mark the "Quản lý" link as the current page with `aria-current="page"`.
6. THE MobileNav SHALL list the same role-filtered links as the TopMenu.

### Requirement 7: Shared section navigation

**User Story:** As an Admin or Manager, I want the existing subpages to share the section navigation, so that I can move between functions without returning to the overview.

#### Acceptance Criteria

1. THE Admin_Subpage SHALL display the Admin Section_Nav with the link to the current page marked `aria-current="page"`.
2. THE Manager_Subpage SHALL display the Manager Section_Nav with the link to the current page marked `aria-current="page"`.
3. THE Section_Nav SHALL be defined once in a shared frontend component and be reused by Admin_Page, Manager_Page and every subpage of the same area.
4. WHEN a subpage is displayed, THE Section_Nav SHALL include a link back to the area overview (`/admin` or `/manager`).
5. THE Admin_Subpage and Manager_Subpage SHALL retain their existing functions, endpoints and permission checks unchanged.

### Requirement 8: Responsive layout

**User Story:** As a user on a phone, I want both pages to work on a small screen, so that I can check the system from a mobile device.

#### Acceptance Criteria

1. WHILE the viewport width is at or above Breakpoint_Mobile, THE Admin_Page and THE Manager_Page SHALL arrange Summary_Cards in at least 2 columns using the Ant_Design `Row` and `Col` grid.
2. WHILE the viewport width is below Breakpoint_Mobile, THE Admin_Page and THE Manager_Page SHALL arrange Summary_Cards and Panels in a single column by giving each `Col` the span 24 below the Ant_Design `md` breakpoint (768 px).
3. WHILE the viewport width is below Breakpoint_Mobile, THE Section_Nav SHALL scroll horizontally without causing page-level horizontal scroll.
4. THE Admin_Page and THE Manager_Page SHALL make every interactive element at least 44 px by 44 px on touch viewports.
5. WHILE the viewport width is 320 px, THE Admin_Page and THE Manager_Page SHALL display all content without horizontal page scroll.

### Requirement 9: Accessibility

**User Story:** As a user relying on a keyboard or assistive technology, I want both pages to be accessible, so that I can use them without a mouse.

#### Acceptance Criteria

1. THE Admin_Page and THE Manager_Page SHALL provide exactly one `h1` element holding the page title.
2. THE Section_Nav SHALL be a `nav` element with an `aria-label` and links reachable in DOM order by the Tab key.
3. THE Summary_Card SHALL expose its label and value to assistive technology as text within one link element.
4. WHILE a Panel or Summary_Card is loading, THE Admin_Page and THE Manager_Page SHALL set `aria-busy="true"` on that element.
5. WHEN a request fails, THE Admin_Page and THE Manager_Page SHALL announce the error message through an element with `role="alert"`.
6. THE Admin_Page and THE Manager_Page SHALL use text and foreground/background color pairs with a contrast ratio of at least 4.5:1, including the Theme_Token values and the Ant_Design `Tag` and `Alert` variants.
7. WHEN an Ant_Design component receives keyboard focus, THE Admin_Page and THE Manager_Page SHALL display a visible focus indicator on that component.
8. THE Admin_Page and THE Manager_Page SHALL give each Ant_Design `Table` a caption or `aria-label` that names its content.

### Requirement 10: Conventions and testing

**User Story:** As a maintainer, I want the new pages to follow the existing codebase conventions, so that they are consistent and testable.

#### Acceptance Criteria

1. THE Admin_Page SHALL reside in `resources/js/pages/admin/` and THE Manager_Page SHALL reside in `resources/js/pages/manager/`.
2. THE LaraNAS SHALL register `GET /admin` and `GET /manager` as rows in the Area_Route_Map in `src/routes/areas.rs` with Area `Admin` and Area `Manager` respectively.
3. THE Admin_Page and THE Manager_Page SHALL show all user-visible text in Vietnamese.
4. THE Admin_Page and THE Manager_Page SHALL call the API through `resources/js/lib/api.ts`.
5. THE LaraNAS SHALL include feature tests that verify, for each of `GET /admin` and `GET /manager`, the redirect for a guest, the redirect for an insufficient role, and a successful Inertia response for a permitted role.
6. THE LaraNAS SHALL include vitest tests under `tests/js/` that verify role-filtered link visibility in `TopMenu` and the rendering of loading, error and empty states for each Summary_Card and Panel.
7. THE LaraNAS SHALL pass `bun run types:check`, `bun run check`, and `cargo clippy --all-targets` with zero warnings after the change.
8. THE vitest tests under `tests/js/` SHALL run the Ant_Design components in the `jsdom` environment, with the `window.matchMedia` stub that Ant_Design `Row`/`Col` requires.

### Requirement 11: Ant Design components

**User Story:** As a maintainer, I want the two overview pages built from Ant Design components, so that the UI is consistent and needs little custom markup.

#### Acceptance Criteria

1. THE Admin_Page and THE Manager_Page SHALL build the page frame, Section_Nav, Summary_Cards, Panels, states and tags from Ant_Design components.
2. THE Section_Nav SHALL use the Ant_Design `Menu` component with `mode="horizontal"`.
3. THE Summary_Card SHALL use the Ant_Design `Card` component containing the Ant_Design `Statistic` component.
4. THE Panel SHALL use the Ant_Design `Card` component, and each Panel that lists rows SHALL use the Ant_Design `Table` component with `pagination={false}`.
5. THE Admin_Page and THE Manager_Page SHALL arrange Summary_Cards and Panels with the Ant_Design `Row` and `Col` components.
6. WHILE a Summary_Card or Panel is loading, THE Admin_Page and THE Manager_Page SHALL display the Ant_Design `Skeleton` component in that element.
7. IF a request for a Summary_Card or Panel fails, THEN THE Admin_Page and THE Manager_Page SHALL display the Envelope `message` in an Ant_Design `Alert` with `type="error"` inside that element.
8. IF every API request of the page fails with HTTP status 401 or 403, THEN THE Admin_Page and THE Manager_Page SHALL display the Ant_Design `Result` component with the Envelope `message` and a link to `/`.
9. THE Admin_Page and THE Manager_Page SHALL display Disk_Health states, login results and role labels with the Ant_Design `Tag` component, each carrying a text label.
10. WHEN a Panel has no rows, THE Admin_Page and THE Manager_Page SHALL display the Ant_Design `Empty` component.
11. WHEN the Admin or Manager selects a Section_Nav item, THE Section_Nav SHALL navigate through Inertia `Link` without a full page reload.
12. WHILE the current URL matches a Section_Nav item, THE Section_Nav SHALL set that `Menu` item as selected and mark its link with `aria-current="page"`.

### Requirement 12: Ant Design setup, locale and theme

**User Story:** As a maintainer, I want Ant Design installed and configured once, so that it works with the existing Tailwind frontend without conflicts or heavy bundles.

#### Acceptance Criteria

1. THE LaraNAS SHALL declare `antd` in the `dependencies` of `package.json`, using a version that supports React `^19.3.0`.
2. THE LaraNAS SHALL commit the lockfile change produced by installing `antd`.
3. THE Admin_Page and THE Manager_Page SHALL render inside one shared Antd_Provider component defined once under `resources/js/components/`.
4. THE Antd_Provider SHALL pass the Antd_Locale to `ConfigProvider` so that built-in Ant_Design texts appear in Vietnamese.
5. THE Antd_Provider SHALL define Theme_Token values for primary color, border radius and font family equal to the values used by the existing Tailwind styling of `TopMenu`.
6. THE Antd_Provider SHALL scope Ant_Design styles with the `@ant-design/cssinjs` layer option so that Tailwind utility classes keep precedence over Ant_Design styles.
7. THE Admin_Page and THE Manager_Page SHALL leave the look and behavior of `TopMenu`, `MobileNav` and every existing page outside `/admin` and `/manager` unchanged.
8. THE Admin_Page and THE Manager_Page SHALL import each Ant_Design component by name from `antd` and import no icon set other than the named icons used.
9. WHEN `bun run build` completes, THE LaraNAS SHALL emit the Ant_Design code only in chunks loaded by pages that import it, and the Home, Login and Register pages SHALL load no Ant_Design chunk.
10. WHERE server-side rendering is enabled through `bun run build:ssr`, THE Antd_Provider SHALL render Ant_Design styles on the server so that the first paint matches the client render without a hydration warning.
11. IF Ant_Design styles and Tailwind styles conflict on an element, THEN THE Antd_Provider SHALL resolve the conflict through the layer order and not through `!important`.
