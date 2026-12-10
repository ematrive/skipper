<?php
// Fake SinLog provisioning API (/api/provisioning/v1) for tests/procedures.rs: `php -S` router
// started in a folder with a `.env` (AUTH_INTERNAL_API_TOKEN). It keeps users and machines in
// state.json and logs each request (never the password: only its length) in requests.log.
$dir = __DIR__;
$env = parse_ini_file("$dir/.env", false, INI_SCANNER_RAW);
$state = is_file("$dir/state.json") ? json_decode(file_get_contents("$dir/state.json"), true) : ['users' => ['esiste' => ['email' => 'e@x.it']], 'machines' => []];
$method = $_SERVER['REQUEST_METHOD'];
$path = parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH);
$dry = ($_GET['dry_run'] ?? '') === '1';
$raw = file_get_contents('php://input');
$body = $raw === '' ? [] : json_decode($raw, true);

function reply(int $code, array $data, array $headers = []): void
{
    http_response_code($code);
    header('Content-Type: application/json');
    foreach ($headers as $k => $v) {
        header("$k: $v");
    }
    echo json_encode($data);
}

$logged = $body;
if (is_array($logged) && isset($logged['password'])) {
    $logged['pwlen'] = strlen($logged['password']);
    unset($logged['password']);
}
file_put_contents("$dir/requests.log", json_encode(['m' => $method, 'p' => $_SERVER['REQUEST_URI'], 'host' => $_SERVER['HTTP_HOST'] ?? '', 'b' => $logged]) . "\n", FILE_APPEND);

if (($_SERVER['HTTP_AUTHORIZATION'] ?? '') !== 'Bearer ' . $env['AUTH_INTERNAL_API_TOKEN']) {
    reply(401, ['ok' => false, 'status' => 'unauthorized', 'message' => 'Token non valido']);
    return true;
}
// The first request of all is rate limited once (the engine waits and tries again).
if (!is_file("$dir/limited")) {
    touch("$dir/limited");
    reply(429, ['ok' => false, 'status' => 'too_many_requests'], ['Retry-After' => '1']);
    return true;
}
$base = '/api/provisioning/v1';
if ($method === 'GET' && $path === "$base/meta") {
    reply(200, ['ok' => true, 'status' => 'found', 'data' => [
        'app_version' => 'v2.0.5', 'auth_mode' => 'standalone', 'app_url' => 'https://test.example.com',
        'users' => [
            'lingue' => [['value' => 'it', 'label' => 'Italiano'], ['value' => 'en', 'label' => 'English']],
            'temi' => [['value' => 'light', 'label' => 'Chiaro'], ['value' => 'dark', 'label' => 'Scuro']],
            'profili' => [['code' => 'OPX', 'label' => 'Operatore', 'sections' => true], ['code' => 'GUT', 'label' => 'Gestione utenti', 'sections' => false]],
            'password_min' => 8, 'writable' => true,
        ],
        'sezioni' => [['code' => 'S1', 'label' => 'Sezione 1'], ['code' => 'S2', 'label' => 'Sezione 2']],
        'machines' => ['versioni' => ['doss' => ['DSORT'], 'utp' => ['1', '2', '3']]],
    ]]);
} elseif ($method === 'GET' && $path === "$base/machine-types") {
    reply(200, ['ok' => true, 'status' => 'found', 'count' => 2, 'data' => [
        ['codice' => 'PRESSA', 'sezione' => 'S1', 'descrizione' => 'Pressa'],
        ['codice' => 'TORNIO', 'sezione' => 'S2', 'descrizione' => 'Tornio'],
    ]]);
} elseif ($method === 'GET' && $path === "$base/machine-groups") {
    reply(200, ['ok' => true, 'status' => 'found', 'count' => 1, 'data' => [['sezione' => 'S1', 'codice' => 'G1', 'descrizione' => 'Gruppo 1']]]);
} elseif ($method === 'PUT' && preg_match("#^$base/(users|machines)/([^/]+)$#", $path, $m)) {
    $kind = $m[1];
    $key = strtolower(rawurldecode($m[2]));
    $errors = [];
    if ($kind === 'users') {
        foreach (['email', 'firstname', 'lastname', 'lingua', 'theme', 'password'] as $f) {
            if (empty($body[$f])) {
                $errors[$f] = ['Obbligatorio'];
            }
        }
        foreach ($body['profili'] ?? [] as $p) {
            if (!isset($p['code'], $p['sections']) || !is_array($p['sections'])) {
                $errors['profili'] = ['Formato non valido'];
            }
        }
        if (isset($body['pin']) && $body['pin'] === '') {
            $errors['pin'] = ['Vuoto'];
        }
    } else {
        if (!in_array($body['tipologia'] ?? '', ['PRESSA', 'TORNIO'], true)) {
            $errors['tipologia'] = ['Tipologia inesistente'];
        }
        if (isset($body['versione'])) {
            $errors['versione'] = ['Non ammessa per questa tipologia'];
        }
    }
    if ($errors) {
        reply(422, ['ok' => false, 'status' => 'invalid', 'key' => $key, 'dry_run' => $dry, 'errors' => $errors]);
    } elseif (isset($state[$kind][$key])) {
        reply(200, ['ok' => true, 'status' => 'unchanged', 'key' => $key, 'dry_run' => $dry]);
    } else {
        if (!$dry) {
            $state[$kind][$key] = array_diff_key($body, ['password' => 1]);
            file_put_contents("$dir/state.json", json_encode($state));
        }
        reply($dry ? 200 : 201, ['ok' => true, 'status' => 'created', 'key' => $key, 'dry_run' => $dry, 'data' => ['codice' => $key]]);
    }
} else {
    reply(404, ['ok' => false, 'status' => 'not_found']);
}
return true;
