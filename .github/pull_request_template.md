## What changed / Что изменено

<!-- e.g. "added SomeApp cache to the knowledge base" / например: «добавил кэш SomeApp в базу знаний» -->

## Checklist / Проверка

- [ ] `cargo run --release -- --check-kb` (or `DiskExplain.exe --check-kb --kb assets\knowledge_base.json`) passes / база в порядке
- [ ] `cargo test --release` passes / тесты проходят
- [ ] No personal user names in paths, only `%USERPROFILE%`, `%LOCALAPPDATA%` etc. / в путях нет моего имени пользователя
- [ ] For 🟢 entries: deleting really breaks nothing, and `how` describes the right way to clean / для 🟢: удаление ничего не ломает, в `how` описан правильный способ
