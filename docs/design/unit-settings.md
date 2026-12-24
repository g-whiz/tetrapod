# Unit Settings

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | The settings of the unit that belong to no project, and the number of the last project |

## Abstract

The unit remembers a few settings that belong to no project, such as whether it asks before it saves. This document proposes to keep them in the unused rest of a page that every save writes anyway, so they take no flash from the samples. A change of a setting without a save writes a whole copy of a project or a deletion mark. The alternative is an area of two sectors, which makes such a change cheaper and costs drum sounds. No code exists for either.

## 1. Introduction

One value needs a place outside the projects: the setting that makes the unit ask before it saves. By default, the unit saves the open project without a question when the user opens another one. The owner wants it to "auto-save by default, but have a global setting that can be toggled so that saves ask for confirmation" (OD-59).

A second value is a proposal of this document. The unit starts with a list of the projects (OD-60), and this list could select the last project in advance. The owner has not decided that.

Everything else here is a proposal too. Section 3 of `docs/design/architecture.md` holds the owner decisions.

These are out of scope: the projects themselves (`docs/design/project-format.md`), the screen on which the user changes a setting, and the calibration and the Bluetooth address of the unit, which this firmware never writes (SAFE-3 in Section 4 of `docs/design/device-access.md`).

## 2. Terminology

Section 2 of `docs/design/project-format.md` defines project slot, sector, page, and weak bit.

- setting: A value that belongs to the unit and not to a project.
- record: All settings together, in the form in which flash holds them.
- counter: A number in each record that says which of two records is newer.
- current record: The record whose settings are in effect at a start.

## 3. Settings

| Identifier | Setting | Bytes | Values | Default |
| --- | --- | --- | --- | --- |
| `0x01` | Ask before saving (OD-59) | 1 | 0 off, 1 on | Off |
| `0x02` | Last project | 1 | Project slot 0 to 3, or `0xFF` for none | None |

The last project is the project slot that a save has written last. If that slot is empty or its project is refused at the next start, the list selects the first project that opens.

A setting that is missing or has a value outside its range takes its default, and the others stay in effect. A project is refused as a whole in such a case, but here a refusal would cost the user every other setting.

## 4. Place in Flash

| Place | For | Against |
| --- | --- | --- |
| The confirmation page of each copy in the project store (recommended) | It takes no room from the samples, because 244 bytes of this page are unused. The writable range of the firmware stays as proposed. | A change without a save has to write a copy of a project. The protocol of the store changes, so its tests and searches have to run again. |
| Two sectors of the free 16 KiB, `0xC6000..0xC8000` (Section 7) | A change writes one page, and the project store stays as it is | The proposed set of drum sounds in Section 7.2 of `docs/design/architecture.md` lacks 7,680 bytes (calculated: 8,192 bytes less 512 free ones). The owner would have to give up about 0.7 s of recordings in 4 bits at 22.05 kHz. |
| One of these sectors | The drum sounds lack 3,584 bytes instead (calculated) | A power cut during its erase, which comes with every 16th record, loses all settings |
| The pages that the largest project leaves in each flash place, 6 of 64 | No other flash is needed, and a change writes one page | A save of a large project erases them. The records would have to move first, and an interrupted write would hit a sector that holds a project. |
| `0xDC000..0xE0000`, above the application area | No flash of the project is needed, and the range was blank on this unit (Section 4.2 of `docs/research/hardware.md`) | The range lies outside the area that this firmware may write, so the owner has to approve it (SAFE-8 in Section 4 of `docs/design/device-access.md`). Stock V15 stages updates there. |
| None | No code and no wear | The unit forgets the setting of OD-59 at each start, and then saves without a question |

The recommendation follows from what the settings are worth. The user changes them rarely, so an expensive change does no harm, and drum sounds are heard all the time.

## 5. Settings in the Project Store

### 5.1. Record

The confirmation of a copy takes 12 bytes at offset 256 of its flash place (Section 5.2 of `docs/design/project-format.md`). The record follows it in the same page. All numbers are little-endian.

| Offset | Bytes | Field |
| --- | --- | --- |
| 268 | 4 | Counter, from 1 |
| 272 | 2 | Length of the entries, 0 to 232 |
| 274 | 2 | Reserved, 0 |
| 276 | 4 | CRC-32 of the bytes 268 to 275 and of the entries |
| 280 | 0 to 232 | Entries |

The bytes after the entries are `0xFF`. A record is valid if its copy is confirmed, its CRC matches, its counter is not 0, its length is at most 232, and its reserved bytes are 0. A fault in a record does not affect the project of the copy.

An entry has an identifier (1 byte), the length of its value (1 byte), and the value. Identifiers are strictly ascending. An entry that ends after the entries of the record, or an identifier out of order, ends the reading, and the settings before it stay in effect. A firmware that does not know an identifier copies the entry unchanged into each new record. An identifier never gets another meaning.

### 5.2. Reading and Writing

At a start, the current record is the valid one with the highest counter. If there is none, all settings have their defaults.

Every save and every deletion mark writes the settings that are in effect, with a counter that is 1 higher than the highest one that the store has read or written since the start. The store keeps this number in RAM, also when the record with it cannot be read any more. Otherwise, a record that comes back after a failed erase could have the same number as a later one, or a higher one, and win.

A save of an unchanged project and a repeated deletion write nothing in the present store: `Store::save` returns `AlreadySaved`, and `Store::delete` returns `None`. With settings, both also have to compare the settings in effect with the current record, and write if they differ. A change would otherwise be lost although the unit reported a save. The last write therefore always holds the current record. The store never overwrites the present copy of a project slot before a newer one is confirmed, and that newer one holds the settings as well.

A change of a setting without a save writes one copy more, with the steps of Section 7.2 of `docs/design/project-format.md`:

- If a project slot is empty, the unit writes a deletion mark for it. That erases 1 sector and programs 3 pages, the zeros included.
- If all 4 project slots hold a project, the unit copies the smallest one that is sound from its flash place to a free one, with the next sequence number. The time is that of a save of this project (Section 7.7 of `docs/design/project-format.md`).

Such a change costs more than these writes:

- The first write after a start also cleans every place without a valid header, which takes up to 99 ms more (Section 7.7 of `docs/design/project-format.md`).
- With 4 projects, only one place is free. It holds the last older version of a project, which the store could still open if the present copy were damaged. The change overwrites that version.
- If the free place holds a damaged newer copy that the store keeps, the change ends with `DamagedCopy`, as a save of another project would. The unit then has to ask the user about a project before it can store a setting.
- The store recognizes an unchanged project only after its own last write. The next save of the open project therefore writes it again, even if nothing in it has changed.

The unit writes only while playback is stopped. A setting that the user changes during playback takes effect at once, and the unit writes it when playback stops. A save that comes first takes it along, so nothing more is written. Until then, switching off loses the change. If the write fails, the setting holds until the unit is switched off, and the screen says that it was not stored.

Opening a project writes nothing for the settings. The save of the project that was open before (OD-59) takes them along. The alternative was to remember the project that was opened last. It was rejected, because each opening would then cost a write of a whole project.

### 5.3. Power Cuts and Faults

| Event | Next start |
| --- | --- |
| Power cut before the confirmation | The old settings |
| Power cut during the confirmation | The old or the new settings, together with the old or the new copy |
| Damaged copy | A damaged body does not affect the record. If the confirmation is damaged, the record with the next lower counter is current. |
| Deletion by erasing, without a mark | If the erased copy held the current record, the one with the next lower counter is current until the next write |

After a cut, the record in a weak confirmation can be valid at one start and invalid at the next. If it is invalid at the start before the next write, the store does not know its counter, and both records get the same number. Of two records with the same counter, the one in the lower flash place counts, so the settings from before the last change can come back. The sequence numbers of the store have a similar gap (Section 7.3 of `docs/design/project-format.md`), and there it can cost a project. Here the user sets a value again.

### 5.4. Wear

A save writes the record in a page that it programs anyway, so it causes no more wear. A change without a save wears the store like one save (Section 7.6 of `docs/design/project-format.md`), and can cause the next save to write once more than it had to.

## 6. Interface

The record belongs to `Store` in `vave-project` (proposal). It gets a function that returns the settings of the current record, and `Store::save` and `Store::delete` take the settings that are in effect. A third writer, beside `Save` and `Delete`, copies a stored project without decoding it, because the open project may have unsaved changes.

The alternative of Section 7 would be a module of its own with a flash trait of its own, which can name only the two sectors and their 32 pages.

## 7. Alternative: a Log in Two Sectors

Each change adds a record on the next blank page of `0xC6000..0xC8000`, so most changes need no erase. `0xC4000..0xC6000` stays free and still joins the samples without a gap. The allow-list of the flash routine would then contain `0xC6000..0xDC000` (Section 9.2 of `docs/design/device-access.md`), and a package would have to end below `0xC6000`. The owner decides both.

A record fills one page and has the fields of Section 5.1, with a magic number before them. In place of the counter, it has a round, which rises by 1 each time the unit begins a new sector. The current record is the valid one with the highest round and, of several with that round, the one on the last page.

A change takes these steps, one per call:

1. If the first page of the other sector is neither blank nor a valid record, erase that sector.
2. Find the first blank page after the last one that is not blank in the sector of the current record. If there is one, go on with step 4 and the round of the current record.
3. Otherwise erase the other sector, even if it reads as blank. Go on with its first page and a round that is 1 higher.
4. Program the record, read the page back, and compare all of it. After an error, go on with the next page.

A power cut leaves the old or the new settings. Two cases need more than one:

- A program that is cut very early can leave a page that reads as blank although it has weak bits. The next record goes to the same page and can become invalid later. The unit then shows the settings from before the last change, and this design accepts that.
- Such a cut hits the last page of a sector. If that page does not read as blank at the next start, the next change begins the other sector, and a second cut leaves a weak record there, with the higher round. If it reads as invalid and the last page of the old sector reads as blank at the start after that, a further change goes to that page, with the lower round. The weak record could become valid later and win against it. Step 1 prevents that, because it erases the weak record first.

Each sector holds 16 records and is erased once for every 32 changes. The data sheets of both flash chips give 100,000 erase cycles (Section 7.6 of `docs/design/project-format.md`), so the area lasts for 3.2 million changes (calculated). If the P25Q80H erases a page with each program, as a comment on it says (Section 7.2 of `docs/design/project-format.md`), it is 1.6 million.

## 8. Host Tests

These tests belong to the implementation of Section 5:

- Any sequence of saves, deletions, and changes gives the last settings after a start.
- A cut before, during, and after each write gives the old or the new settings, and every project stays as the tests of the store require. Weak bits read at random at each start.
- The exhaustive searches of the store run again with the changed writer and with the copy of a stored project.
- A copied project has the same body bytes, and a damaged one is never copied.
- Random bytes, records with a corrected CRC, and unknown entries cause no panic, and unknown entries survive a change.
- A change to the same value writes nothing.
- A save of an unchanged project and a repeated deletion write after a change of a setting, and only then.
- A record that cannot be read after a failed erase, and comes back at a later start, never wins against a record of a later write in the same session.

## 9. Open Questions

Questions for the owner:

1. Do the settings stay in the project store, where they cost no sounds (Section 5)? The alternative takes 8 KiB of the free 16 KiB (OD-58, question 15 in Section 10 of `docs/design/architecture.md`), and the proposed drum sounds would then lack 7,680 bytes.
2. Is it right that a setting that is changed during playback is stored only when playback stops (Section 5.2)?
3. Should the list at power-on select a project in advance, and is the one that was saved last the right one (Section 3)?
4. Which other settings belong to the unit? The record has room for 232 bytes of entries.

Technical questions:

5. The questions about the behaviour of the flash chips after an interrupted write apply here too (questions 5, 6, and 8 in Section 12 of `docs/design/project-format.md`).

## 10. Security Considerations

The attacker supplies the content of the flash, for example in a restored backup. Crafted records may set any setting to any allowed value, and may not cause a panic or unbounded work. The reader checks each length, identifier, and value before use, and its loops are bounded by the 5 flash places and the 232 bytes of a record.

A crafted record with the counter `0xFFFFFFFF` leaves no higher number. The next record then begins with 1, and the crafted one stays current until its copy is overwritten. The setting that the user sees is the one in effect, so the user can notice this.

## 11. Operational Considerations

| Failure | Result | Recovery |
| --- | --- | --- |
| Power cut during a change | The old or the new settings | Change the setting again |
| Switching off during playback after a change | The old settings | Change the setting again, and stop playback |
| No good free flash place | The change holds until the unit is switched off, and the screen says so | Delete a project |
| A damaged newer copy in the only free place | The same, unless the user lets the unit replace the copy | Replace or delete the damaged project |
| No valid record, as on a new unit | All settings have their defaults | Set them again |
| Older settings after a fault | The unit may no longer ask before it saves. A save without a question then replaces a version that the user wanted to keep. | Set the value again |
