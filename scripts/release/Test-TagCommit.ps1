<#
.SYNOPSIS
    Fails unless the checked-out commit (HEAD) is the current head of the remote's main branch.

.DESCRIPTION
    Test-ReleaseVersion.ps1 checks the tag, the version and the CHANGELOG, but not the commit: an old
    commit that carries the same version would pass it and ship without later fixes. This script
    fetches the branch and compares its head with HEAD. It demands equality, not ancestry, because an
    old release branch is an ancestor of main too.

.PARAMETER RepoPath
    Path to the checked-out repository. Defaults to the current directory.

.PARAMETER Remote
    Remote to fetch from. Defaults to origin.

.PARAMETER Branch
    Branch whose head the release commit must equal. Defaults to main.
#>
[CmdletBinding()]
param(
    [string]$RepoPath = '.',
    [string]$Remote = 'origin',
    [string]$Branch = 'main'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# A native command's failure does not stop a PowerShell script, so every git call is checked.
& git -C $RepoPath fetch --quiet --no-tags $Remote "refs/heads/$Branch"
if ($LASTEXITCODE -ne 0) {
    throw "git fetch of '$Branch' from '$Remote' failed (exit code $LASTEXITCODE) -- cannot prove that the tagged commit is the head of '$Branch'."
}

$branchHead = & git -C $RepoPath rev-parse FETCH_HEAD
if ($LASTEXITCODE -ne 0) {
    throw "git rev-parse FETCH_HEAD failed (exit code $LASTEXITCODE)."
}

$head = & git -C $RepoPath rev-parse HEAD
if ($LASTEXITCODE -ne 0) {
    throw "git rev-parse HEAD failed (exit code $LASTEXITCODE)."
}

if ($head -cne $branchHead) {
    throw "Commit '$head' is not the head of '$Remote/$Branch' ('$branchHead') -- tag the current head of '$Branch', and merge nothing to it between tagging and publishing. See docs/runbooks/RELEASE_CHECKLIST.md."
}

Write-Host "OK: HEAD '$head' is the head of '$Remote/$Branch'"
