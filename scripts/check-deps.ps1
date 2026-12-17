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
        'axiom-core', 'axiom-runtime', 'axiom-fps', 'axiom-rts', 'axiom-action',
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
        'axiom-ui-axiom-adapter',
        'axiom-ui'
    )

    $violations = @()
    foreach ($crateName in $checkedCrates) {
        $rootPkg = $meta.packages | Where-Object { $_.name -eq $crateName } | Select-Object -First 1
        if (-not $rootPkg) {
            $violations += "Missing expected workspace crate: $crateName"
            continue
        }
        # BFS over ALL dependency kinds (normal + dev + build) for forbidden engine/egui/bevy check (`P3.2`)
        $visitedAll = @{}
        $queueAll = New-Object System.Collections.Queue
        $queueAll.Enqueue($rootPkg.id)
        $visitedAll[$rootPkg.id] = $true
        $allClosureNames = @()
        $crateViolations = @()
        while ($queueAll.Count -gt 0) {
            $cur = $queueAll.Dequeue()
            $node = $resolveById[$cur]
            if (-not $node) { continue }
            foreach ($dep in $node.deps) {
                $depPkg = $pkgById[$dep.pkg]
                if ($depPkg) {
                    $allClosureNames += $depPkg.name
                    if ($forbidden -contains $depPkg.name) {
                        $msg = "ARCH-01 violation: $crateName depends (normal/dev/build) on forbidden crate $($depPkg.name)"
                        $crateViolations += $msg
                        $violations += $msg
                    }
                }
                if (-not $visitedAll.ContainsKey($dep.pkg)) {
                    $visitedAll[$dep.pkg] = $true
                    $queueAll.Enqueue($dep.pkg)
                }
            }
        }

        # Also track normal-only closure for backend-free constraints on core/render
        $visitedNormal = @{}
        $queueNormal = New-Object System.Collections.Queue
        $queueNormal.Enqueue($rootPkg.id)
        $visitedNormal[$rootPkg.id] = $true
        $normalClosureNames = @()
        while ($queueNormal.Count -gt 0) {
            $cur = $queueNormal.Dequeue()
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
                    $normalClosureNames += $depPkg.name
                }
                if (-not $visitedNormal.ContainsKey($dep.pkg)) {
                    $visitedNormal[$dep.pkg] = $true
                    $queueNormal.Enqueue($dep.pkg)
                }
            }
        }

        # Core-specific extra constraint: axiom-ui-core must not depend on wgpu/winit/naga
        if ($crateName -eq 'axiom-ui-core') {
            foreach ($gpuCrate in @('wgpu', 'winit', 'naga', 'arboard', 'accesskit')) {
                if ($normalClosureNames -contains $gpuCrate) {
                    $msg = "ARCH-01 violation: axiom-ui-core must stay backend/platform-free, found $gpuCrate"
                    $crateViolations += $msg
                    $violations += $msg
                }
            }
        }
        # Render-specific extra constraint: axiom-ui-render must not depend on winit
        if ($crateName -eq 'axiom-ui-render') {
            if ($normalClosureNames -contains 'winit') {
                $msg = "ARCH-01 violation: axiom-ui-render must stay windowing-free, found winit"
                $crateViolations += $msg
                $violations += $msg
            }
        }
        $status = if ($crateViolations.Count -eq 0) { "OK " } else { "ERR" }
        Write-Output ("{0} {1,-24} ({2} normal / {3} all-kinds deps, {4} forbidden)" -f `
            $status, `
            $crateName, `
            ($normalClosureNames | Select-Object -Unique).Count, `
            ($allClosureNames | Select-Object -Unique).Count, `
            $crateViolations.Count)
    }

    if ($violations.Count -gt 0) {
        $violations | ForEach-Object { Write-Error $_ }
        exit 1
    }
    Write-Output "PASS: ARCH-01 dependency boundary check succeeded."
} finally {
    Pop-Location
}
