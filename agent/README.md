# Ovoz

Windows uchun ovozli yordamchi: **Fn+Home** ni bosasiz, topshiriqni o'zbekcha aytasiz, u Claude Code'da ochiladi va bajariladi.

1. Tugma bosilganda signal chalinadi va mikrofon yoqiladi.
2. Gapirib bo'lib 2 soniya jim tursangiz (yoki tugmani yana bossangiz), yozish tugaydi.
3. tinyasr nutqni shu kompyuterning o'zida matnga aylantiradi. Ovoz internetga yuborilmaydi, Claude'ga faqat matn boradi.
4. Yangi oynada Claude Code shu topshiriq bilan ochiladi. Fayl o'zgartirish yoki buyruq ishga tushirishdan oldin u odatdagidek ruxsat so'raydi.

## Kerak bo'ladi

Claude Code. PowerShell'da: `irm https://claude.ai/install.ps1 | iex`, keyin `claude` deb yozib hisobingizga kiring.

## Ishga tushirish

`ovoz.exe` ni oching. Birinchi safar u avval Home, keyin Fn+Home ni bosishni so'raydi va eslab qoladi. Oyna ochiq turguncha tugma ishlaydi.

Fn tugmasini klaviaturaning o'zi qayta ishlaydi, Windows uni ko'rmaydi. Shuning uchun dastur Fn+Home yuboradigan kodni o'rganib oladi. Ba'zi klaviaturalarda bu kod oddiy Home bilan bir xil yoki umuman yo'q. Unda dastur buni aytadi va boshqa birikma (masalan, Ctrl+Home) tanlashni so'raydi. Tugmani keyin almashtirish: `ovoz setup`.

## Sozlamalar

`ovoz.exe` yonidagi `ovoz.conf`:

| | |
|---|---|
| `folder` | Claude ishlaydigan papka (odatda `C:\Users\<ism>\Ovoz`) |
| `lang` | `uz-Latn`, `uz-Cyrl` yoki `uz-Latin-Russian` |
| `model` | `models` papkasidagi model. Ruscha uchun `en-ru-uk.tzf` va `lang = ru` |

## Yig'ish

```
cargo build --release
```

`target\release\ovoz.exe` yonidagi `models` papkasiga repodagi `models/uz.tzf.gz` va `models/silero_vad.onnx.gz` ni qo'ying. Tekshirish uchun `ovoz wav yozuv.wav` (16 kHz, mono, 16 bit) matnni ko'rsatadi, Claude'ni ochmaydi.
