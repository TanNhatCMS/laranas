use laravel::db::Transaction;

// Dong `changes` cua folder mang cha cua no (P5), de nguoi dang xem folder cha
// thay folder con moi / doi ten / xoa. Dong cua file de NULL (`folder_id` da la
// folder chua file).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("changes", |table| {
            table.big_integer("parent_folder_id").nullable();
            table.index(["parent_folder_id"]);
        })
        .await
}
