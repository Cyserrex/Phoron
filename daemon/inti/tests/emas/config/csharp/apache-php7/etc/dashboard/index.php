<?php
// Dibuat otomatis oleh Phoron {VERSI}.
// Jangan disunting: berkas ini ditulis ulang tiap kali konfigurasi dibuat.
$phoron = array(
  'versi'   => '{VERSI}',
  'profil'  => 'PHP 7',
  'php'     => '5.6.40',
  'web'     => 'httpd-2.4.57-win64-VS16',
  'mysql'   => '10.1.36',
  'dbport'  => 3306,
  'akar'    => '{AKAR_GANDA}\\kerja\\apache-php7\\www',
  'situs'   => array(
    array('nama' => 'aset', 'url' => 'http://aset.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\www\\aset', 'php' => '5.6.40'),
    array('nama' => 'blog', 'url' => 'http://blog.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\www\\blog', 'php' => '5.6.40'),
    array('nama' => 'Kafé', 'url' => 'http://kafe.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\www\\Kafé', 'php' => '5.6.40'),
    array('nama' => 'laravel', 'url' => 'http://laravel.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\www\\laravel', 'php' => '5.6.40'),
    array('nama' => 'my project', 'url' => 'http://my-project.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\www\\my project', 'php' => '5.6.40'),
    array('nama' => 'o\'brien', 'url' => 'http://o-brien.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\www\\o\'brien', 'php' => '5.6.40'),
    array('nama' => 'api', 'url' => 'http://api.local/', 'folder' => '{AKAR_GANDA}\\kerja\\apache-php7\\proyek2\\api', 'php' => '5.6.40'),
  ),
);
$ext = get_loaded_extensions();
sort($ext);
?>
<!doctype html>
<html lang="id">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Phoron</title>
<style>
  :root { color-scheme: light dark; --bg:#f4f5f7; --kartu:#fff; --teks:#1a1a1c;
          --redup:#6b7280; --garis:#e5e7eb; --aksen:#2563eb; }
  @media (prefers-color-scheme: dark) {
    :root { --bg:#17171a; --kartu:#222226; --teks:#ececf0; --redup:#9ca3af;
            --garis:#33333a; --aksen:#60a5fa; }
  }
  * { box-sizing: border-box; }
  body { margin:0; padding:32px 20px; background:var(--bg); color:var(--teks);
         font:15px/1.6 system-ui,'Segoe UI',sans-serif; }
  .bungkus { max-width:960px; margin:0 auto; }
  header { display:flex; align-items:baseline; gap:12px; margin-bottom:4px; }
  h1 { font-size:30px; margin:0; letter-spacing:-.5px; }
  .versi { color:var(--redup); font-size:13px; }
  .sub { color:var(--redup); margin:0 0 26px; }
  .kisi { display:grid; grid-template-columns:repeat(auto-fit,minmax(180px,1fr));
          gap:14px; margin-bottom:26px; }
  .kartu { background:var(--kartu); border:1px solid var(--garis); border-radius:10px;
           padding:14px 16px; }
  .label { color:var(--redup); font-size:11px; text-transform:uppercase;
           letter-spacing:.6px; margin-bottom:3px; }
  .nilai { font-size:20px; font-weight:600; }
  .kecil { color:var(--redup); font-size:12px; word-break:break-all; }
  h2 { font-size:15px; margin:26px 0 10px; }
  ul.situs { list-style:none; margin:0; padding:0; display:grid;
             grid-template-columns:repeat(auto-fit,minmax(240px,1fr)); gap:10px; }
  ul.situs li { background:var(--kartu); border:1px solid var(--garis);
                border-radius:10px; padding:12px 14px; }
  ul.situs a { color:var(--aksen); text-decoration:none; font-weight:600; }
  ul.situs a:hover { text-decoration:underline; }
  .kosong { background:var(--kartu); border:1px dashed var(--garis);
            border-radius:10px; padding:18px; color:var(--redup); }
  .ext { display:flex; flex-wrap:wrap; gap:6px; }
  .ext span { background:var(--kartu); border:1px solid var(--garis);
              border-radius:999px; padding:2px 10px; font-size:12px; }
  footer { margin-top:32px; padding-top:16px; border-top:1px solid var(--garis);
           color:var(--redup); font-size:12px; }
  footer a { color:var(--aksen); }
</style>
</head>
<body>
<div class="bungkus">
  <header>
    <h1>Phoron</h1>
    <span class="versi"><?= htmlspecialchars($phoron['versi']) ?></span>
  </header>
  <p class="sub">Profil aktif: <strong><?= htmlspecialchars($phoron['profil']) ?></strong></p>

  <div class="kisi">
    <div class="kartu">
      <div class="label">PHP</div>
      <div class="nilai"><?= htmlspecialchars(PHP_VERSION) ?></div>
      <div class="kecil"><?= htmlspecialchars(php_sapi_name()) ?></div>
    </div>
    <div class="kartu">
      <div class="label">Web server</div>
      <div class="nilai"><?= htmlspecialchars(isset($_SERVER['SERVER_SOFTWARE'])
            ? preg_replace('/\s.*$/', '', $_SERVER['SERVER_SOFTWARE']) : '-') ?></div>
      <div class="kecil"><?= htmlspecialchars($phoron['web']) ?></div>
    </div>
    <div class="kartu">
      <div class="label">MySQL</div>
      <div class="nilai"><?= htmlspecialchars($phoron['mysql']) ?></div>
      <div class="kecil">port <?= (int)$phoron['dbport'] ?></div>
    </div>
    <div class="kartu">
      <div class="label">Ekstensi</div>
      <div class="nilai"><?= count($ext) ?></div>
      <div class="kecil">termuat</div>
    </div>
  </div>

  <h2>Situs</h2>
  <?php if (count($phoron['situs'])): ?>
    <ul class="situs">
      <?php foreach ($phoron['situs'] as $s): ?>
        <li>
          <a href="<?= htmlspecialchars($s['url']) ?>"><?= htmlspecialchars($s['nama']) ?></a>
          <div class="kecil"><?php if ($s['php'] !== ''): ?>PHP <?= htmlspecialchars($s['php']) ?> &middot; <?php endif; ?><?= htmlspecialchars($s['folder']) ?></div>
        </li>
      <?php endforeach; ?>
    </ul>
  <?php else: ?>
    <div class="kosong">Belum ada subfolder proyek di
      <code><?= htmlspecialchars($phoron['akar']) ?></code>.
      Buat lewat halaman <strong>Situs</strong> di Phoron.</div>
  <?php endif; ?>

  <h2>Ekstensi PHP yang termuat</h2>
  <div class="ext">
    <?php foreach ($ext as $e): ?><span><?= htmlspecialchars($e) ?></span><?php endforeach; ?>
  </div>

  <footer>
    Akar utama <code><?= htmlspecialchars($phoron['akar']) ?></code> &middot;
    <a href="?phpinfo=1">phpinfo()</a> &middot;
    <a href="https://github.com/Cyserrex/Phoron">Phoron di GitHub</a>
  </footer>
</div>
<?php if (isset($_GET['phpinfo'])) { phpinfo(); } ?>
</body>
</html>
