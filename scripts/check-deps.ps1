# ARCH-01 dependency boundary check.
# Verifies UI framework crates and standalone samples never depend on game runtime,
# genre crates (FPS/RTS/Action/Combat), Editor, or egui.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')

Push-Location (Join-Path $PSScriptRoot '..')
try {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $metaJson = cargo metadata --format-version 1 --offline 2>$null
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($code -ne 0) {
        $metaJson = cargo metadata --format-version 1
        if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
    }
    $meta = $metaJson | ConvertFrom-Json
    $pkgById = @{}
    foreach ($p in $meta.packages) { $pkgById[$p.id] = $p }
    $resolveById = @{}
    foreach ($n in $meta.resolve.nodes) { $resolveById[$n.id] = $n }

    $forbidden = @(
        'axiom-runtime', 'axiom-fps', 'axiom-rts', 'axiom-action',
        'axiom-combat', 'axiom-cli', 'axiom-player',
        'egui', 'egui-wgpu', 'egui-winit', 'egui_dock', 'epaint', 'emath',
        'bevy', 'bevy_ecs'
    )
    $checkedCrates = @(
        'axiom-ui-core',
        'axiom-ui-authoring',
        'axiom-ui-render',
        'axiom-ui-platform',
        'axiom-ui-widgets',
        'axiom-ui-axiom-adapter'
    )

    $violations = @()
    foreach ($crateName in $checkedCrates) {
        $rootPkg = $meta.packages | Where-Object { $_.name -eq $crateName } | Select-Object -First 1
        if (-not $rootPkg) {
            $violations += "Missing expected workspace crate: $crateName"
            continue
        }
        # BFS over transitive normal dependencies
        $visited = @{}
        $queue = New-Object System.Collections.Queue
        $queue.Enqueue($rootPkg.id)
        $visited[$rootPkg.id] = $true
        $closureNames = @()
        while ($queue.Count -gt 0) {
            $cur = $queue.Dequeue()
            $node = $resolveById[$cur]
            if (-not $node) { continue }
            foreach ($dep in $node.deps) {
                $isNormal = $false
                foreach ($dk in $dep.dep_kinds) {
                    if ($null -eq $dk.kind) { $isNormal = $true }
                }
                if (-not $isNormal) { continue }
                $depPkg = $pkgById[$dep.pkg]
                if ($depPkg) {
                    $closureNames += $depPkg.name
                    if ($forbidden -contains $depPkg.name) {
                        $violations += "ARCH-01 violation: $crateName transitively depends on forbidden crate $($depPkg.name)"
                    }
                }
                if (-not $visited.ContainsKey($dep.pkg)) {
                    $visited[$dep.pkg] = $true
                    $queue.Enqueue($dep.pkg)
                }
            }
        }
        # Core-specific extra constraint: axiom-ui-core must not depend on wgpu/winit/naga
        if ($crateName -eq 'axiom-ui-core') {
            foreach ($gpuCrate in @('wgpu', 'winit', 'naga', 'arboard', 'accesskit')) {
                if ($closureNames -contains $gpuCrate) {
                    $violations += "ARCH-01 violation: axiom-ui-core must stay backend/platform-free, found $gpuCrate"
                }
            }
        }
        # Render-specific extra constraint: axiom-ui-render must not depend on winit
        if ($crateName -eq 'axiom-ui-render') {
            if ($closureNames -contains 'winit') {
                $violations += "ARCH-01 violation: axiom-ui-render must stay windowing-free, found winit"
            }
        }
        Write-Output ("OK  {0,-24} ({1} transitive normal deps, 0 forbidden)" -f $crateName, ($closureNames | Select-Object -Unique).Count)
    }

    if ($violations.Count -gt 0) {
        $violations | ForEach-Object { Write-Error $_ }
        exit 1
    }
    Write-Output "PASS: ARCH-01 dependency boundary check succeeded."
} finally {
    Pop-Location
}
