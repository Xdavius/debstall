#!/bin/bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
export LC_ALL=C DEBSTALL_PROTOCOL_TEST="$work"
mkdir -p "$work"/{metadata,bin,prefs,data/repo,data/scripts,catalog}
printf '_name="sample"\n_version="1.0"\n' > "$work/metadata/sample"
printf 'file://%s/catalog @local\n' "$work" > "$work/data/repo/debstallrepo"
printf 'sample\n' > "$work/catalog/packagelist"
printf 'Remv sample [1.0]\n' > "$work/preview"
cat > "$work/bin/dpkg-query" <<'SH'
#!/bin/bash
[[ -f $DEBSTALL_PROTOCOL_TEST/removed ]] || printf 'sample\tamd64\t1.0\tinstalled\n'
SH
cat > "$work/bin/dpkg" <<'SH'
#!/bin/bash
case "$1" in
    --print-architecture) printf 'amd64\n' ;;
    --print-foreign-architectures) printf 'i386\n' ;;
    *) exit 99 ;;
esac
SH
cat > "$work/bin/apt-get" <<'SH'
#!/bin/bash
if [[ $1 == -s ]]; then
    cat "$DEBSTALL_PROTOCOL_TEST/preview"
else
    [[ $* == '-y remove sample:amd64' && $DEBIAN_FRONTEND == noninteractive ]] || exit 99
    printf 'APT output from fixture\n'
    touch "$DEBSTALL_PROTOCOL_TEST/removed"
fi
SH
chmod +x "$work/bin/"*
export PATH="$work/bin:$PATH"
printf 'pkgname=sample\narch=(amd64 i386)\n' > "$work/sample.pacscript"
cat > "$work/build-worker.sh" <<'SH'
#!/bin/bash
set -eu
[[ $1 == --arch && $3 == --output ]]
printf 'Building %s\n' "$2"
printf 'fixture\n' > "$4/sample_1.0_$2.deb"
SH
export DEBSTALL_TEST_ENGINE_ROOT="$root"
cat > "$work/data/scripts/recipe-session.sh" <<'SH'
#!/bin/bash
set -eu
printf 'Preparing recipe\n'
reply="$(python3 -IB "$DEBSTALL_TEST_ENGINE_ROOT/libdebstall/recipe_decisions.py" confirm 'Install recipe?' N)"
[[ $reply == yes ]] || exit 1
reply="$(python3 -IB "$DEBSTALL_TEST_ENGINE_ROOT/libdebstall/recipe_decisions.py" select 'Choose packages' none first second)"
[[ $reply == '2' ]]
SH

printf '%s\n' '{"version":1,"id":"launcher","method":"protocol.info"}' | "$root/debstall" --json |
    perl -MJSON::PP -ne 'exit !(decode_json($_)->{result}{version} == 1)'
printf '%s\n' '{"version":1,"id":"engine","method":"protocol.info"}' | "$root/bin/debstall-engine" |
    perl -MJSON::PP -ne 'exit !(decode_json($_)->{result}{version} == 1)'
python3 -IB "$root/libdebstall/inventory_adapter.py" groups "$work/metadata" > "$work/cli-inventory"
cp "$work/preview" "$work/cli-preview"

cat > "$work/service.py" <<'PY'
from pathlib import Path
import os
import subprocess
import sys
from types import SimpleNamespace
from unittest.mock import patch

root, work = map(Path, sys.argv[1:])
sys.path.insert(0, str(root))
from libdebstall import protocol
from libdebstall.transactions import apply_prepared

# Give this fixture the mutation permissions of a privileged service, with
# fake executables and every metadata/preference directory inside the fixture.
def apply_fixture(*args, **kwargs):
    with patch("libdebstall.transactions.os.geteuid", return_value=0):
        return apply_prepared(*args, **kwargs)

def fixture_commit(plan, interactive, output):
    result = subprocess.run(["apt-get", "-y", *plan.arguments], capture_output=True, text=True,
                            env={**os.environ, "DEBIAN_FRONTEND": "noninteractive"})
    output(result.stdout)
    return result.returncode

patch("libdebstall.planning.preview_apt", lambda args: subprocess.check_output(["apt-get", "-s", *args], text=True)).start()
patch("libdebstall.execution._apply_bindings", fixture_commit).start()
privileges = iter((1000, 1000, 0))
with patch.object(protocol, "apply_prepared", apply_fixture), patch.object(protocol, "os", SimpleNamespace(geteuid=lambda: next(privileges))):
    protocol.serve(sys.stdin, sys.stdout, protocol.ProtocolConfig(
        work / "metadata", work / "data", work / "prefs",
        runner=work / "build-worker.sh",
    ))
PY

# A separate client reads and writes JSON lines over the subprocess pipes.
perl - "$root" "$work" <<'PL'
use strict;
use warnings;
use IPC::Open2;
use JSON::PP;

my ($root, $work) = @ARGV;
my $pid = open2(my $out, my $in, 'python3', '-IB', "$work/service.py", $root, $work);
select((select($in), $| = 1)[0]);
my $json = JSON::PP->new->utf8;
my $id = 0;
sub call {
    my ($method, $params, $version) = @_;
    my $next = ++$id;
    print {$in} $json->encode({id => $next, version => $version // 1, method => $method, params => $params // {}}), "\n";
    my @events;
    while (my $line = <$out>) {
        my $reply = $json->decode($line);
        die "wrong response id or protocol version" unless $reply->{id} == $next && $reply->{version} == 1;
        if ($reply->{event}) {
            push @events, $reply->{event}{phase};
        } else {
            return ($reply, \@events);
        }
    }
    die "missing reply";
}
sub contents {
    my ($path) = @_;
    open my $file, '<', $path or die $!;
    local $/;
    return <$file>;
}

print {$in} "{broken\n";
my $invalid = $json->decode(scalar <$out>);
die "bad JSON accepted" unless $invalid->{error}{code} eq 'invalid_json' && !defined($invalid->{id});
my ($bad) = call('groups.list', {}, 2);
die "bad version accepted" unless $bad->{error}{code} eq 'unsupported_version';
($bad) = call('missing.method');
die "bad method accepted" unless $bad->{error}{code} eq 'unknown_method';
($bad) = call('groups.list', {unexpected => 1});
die "bad parameters accepted" unless $bad->{error}{code} eq 'invalid_params';

my ($reply) = call('groups.list');
my $group = $reply->{result}[0];
my $package = $group->{packages}[0];
die "CLI inventory differs" unless contents("$work/cli-inventory") eq "$group->{name}\n  $package->{spec}  $package->{version}\n";
($reply) = call('catalog.search', {query => 'sample'});
die "catalog result" unless $reply->{result}{matches}[0]{identifier} eq 'sample';
($reply) = call('recipes.plan', {recipe => "$work/sample.pacscript", build_only => JSON::PP::true});
die "missing optional build architecture" unless $reply->{result}{optional_architectures}[0] eq 'i386';
my $digest = $reply->{result}{digest};
($reply) = call('recipes.build', {recipe => "$work/sample.pacscript", digest => 'stale', output => "$work/build"});
die "stale recipe accepted" unless $reply->{error}{code} eq 'recipe_changed' && !-e "$work/build";
my ($built, $build_events) = call('recipes.build', {
    recipe => "$work/sample.pacscript", digest => $digest, output => "$work/build", architectures => ['i386'],
});
die "build failed" unless $built->{result}{status} == 0 && @{$built->{result}{artifacts}} == 2;
die "build events differ" unless join(',', @$build_events) eq 'start,output,complete,start,output,complete';
($reply) = call('transactions.prepare_remove', {name => 'sample'});
die "CLI plan differs" unless $reply->{result}{preview} eq contents("$work/cli-preview");
my $token = $reply->{result}{token};
($reply) = call('transactions.confirm', {token => $token, confirmed => JSON::PP::false});
die "cancellation applied" unless $reply->{result}{disposition} eq 'declined' && !-e "$work/removed";
($reply) = call('transactions.confirm', {token => $token, confirmed => JSON::PP::true});
die "replayed token accepted" unless $reply->{error}{code} eq 'unknown_plan';

($reply) = call('transactions.prepare_remove', {name => 'sample'});
$token = $reply->{result}{token};
open my $preview, '>', "$work/preview" or die $!;
print {$preview} "Remv sample [1.0]\nRemv new-dependent [2.0]\n";
close $preview;
($reply) = call('transactions.confirm', {token => $token, confirmed => JSON::PP::true});
die "stale transaction applied" unless $reply->{result}{disposition} eq 'changed' && !-e "$work/removed";

open $preview, '>', "$work/preview" or die $!;
print {$preview} "Remv sample [1.0]\n";
close $preview;
($reply) = call('transactions.prepare_remove', {name => 'sample'});
my ($result, $events) = call('transactions.confirm', {token => $reply->{result}{token}, confirmed => JSON::PP::true});
die "transaction failed" unless $result->{result}{disposition} eq 'applied' && -e "$work/removed";
die "progress stream differs" unless join(',', @$events) eq 'revalidate,apply,output,complete';
die "metadata was not removed" if -e "$work/metadata/sample";
($reply) = call('groups.list');
die "group still reported" unless @{$reply->{result}} == 0;
($reply) = call('transactions.prepare_remove', {name => 'sample'});
die "missing group has no structured error" unless $reply->{error}{code} eq 'not_found';
my $recipe_id = ++$id;
print {$in} $json->encode({id => $recipe_id, version => 1, method => 'recipes.install', params => {recipe => 'sample'}}), "\n";
my @decisions;
my $recipe_finished;
while (my $line = <$out>) {
    my $message = $json->decode($line);
    die "wrong recipe response id" unless $message->{id} == $recipe_id;
    if (!$message->{event}) {
        die "recipe workflow failed" unless $message->{result}{status} == 0 && @decisions == 2;
        $recipe_finished = 1;
        last;
    }
    my $event = $message->{event};
    next unless $event->{phase} eq 'decision';
    push @decisions, $event->{kind};
    my ($busy) = call('groups.list');
    die "accepted another operation during a decision" unless $busy->{error}{code} eq 'decision_pending';
    my ($invalid) = call('recipes.answer', {decision => $event->{decision}, answer => [3]});
    die "accepted an invalid answer" unless $invalid->{error}{code} eq 'invalid_params';
    my $answer = $event->{kind} eq 'confirm' ? JSON::PP::true : [2, 2];
    my ($accepted) = call('recipes.answer', {decision => $event->{decision}, answer => $answer});
    die "valid recipe answer was rejected" unless $accepted->{result}{accepted};
}
die "missing recipe result or decisions" unless $recipe_finished && join(',', @decisions) eq 'confirm,select';
($reply) = call('recipes.answer', {decision => 'old', answer => JSON::PP::true});
die "accepted a recipe answer without a pending decision" unless $reply->{error}{code} eq 'no_pending_decision';
close $in;
close $out;
waitpid $pid, 0;
die "service failed" if $?;
PL

(
    stacktrace() { :; }
    fancy_message() { :; }
    apt_update() { :; }
    GREEN= NC= PURPLE= RED=
    curl() { printf '%s\n' '{"head":{"repo":{"full_name":"test/catalog"},"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","user":{"login":"tester"}}}'; }
    jq() {
        case "$2" in
            .head.repo.full_name) printf 'test/catalog\n' ;;
            .head.sha) printf 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n' ;;
            .user.login) printf 'tester\n' ;;
            *) return 1 ;;
        esac
    }
    install_recipe_request() {
        local expected='https://raw.githubusercontent.com/test/catalog/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
        [[ $1 == "sample@$expected" ]]
        [[ $(< "$DEBSTALL_CATALOG_FILE") == "$expected" ]]
    }
    SCRIPTDIR="$work/data" PACDIR="$work/qa-work" PACKAGE=sample PRNUM=123 METAURL=github:test/catalog
    source "$root/misc/scripts/quality-assurance.sh"
    grep -Fx "file://$work/catalog @local" "$SCRIPTDIR/repo/debstallrepo" > /dev/null
)

printf '%s\n' 'PASS: external JSON client, CLI parity, recipe decisions, consent, plan drift, events and tracking'
