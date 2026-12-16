# Dot-sourced by the read-only inventory checker. Source observations, not schema facts.
function Get-ActionSites([string]$Source, [string]$Path) {
    $production = ($Source -split '#\[cfg\(test\)\]', 2)[0]
    $production = [regex]::Replace($production, '(?m)^\s*//[^\r\n]*', '')
    $constants = [regex]::Matches($production, 'const ACTION:\s*&str\s*=\s*"([^"]+)"\s*;')
    if ([regex]::Matches($production, '\b(?:const|let|static)\s+ACTION\b').Count -ne $constants.Count) {
        throw "Unsupported ACTION declaration: $Path; audit extractor."
    }
    foreach ($constant in $constants) {
        $functions = [regex]::Matches($production.Substring(0, $constant.Index), '\bfn\s+(\w+)')
        if ($functions.Count -eq 0) { throw "ACTION without source method: $Path" }
        [pscustomobject]@{
            Site = "${Path}::$($functions[$functions.Count - 1].Groups[1].Value)"
            Action = $constant.Groups[1].Value
        }
    }
}

function Get-ActionRoute([string]$Action) {
    # These are the current source routing families, not a normative service catalogue.
    $families = @{
        'ver10/device' = 'device'; 'ver10/deviceio' = 'device_io'
        'ver10/media' = 'media'; 'ver20/media' = 'media2'
        'ver20/ptz' = 'ptz'; 'ver20/imaging' = 'imaging'
        'ver10/recording' = 'recording'; 'ver10/search' = 'search'; 'ver10/replay' = 'replay'
        'ver20/analytics' = 'analytics'
    }
    $match = [regex]::Match($Action, '^http://www\.onvif\.org/(ver\d+/[a-z]+)/wsdl/([A-Za-z0-9]+)$')
    if ($match.Success -and $families.ContainsKey($match.Groups[1].Value)) {
        return "$($families[$match.Groups[1].Value]).$($match.Groups[2].Value)"
    }
    $match = [regex]::Match($Action, '^http://(?:www\.onvif\.org/ver10/events/wsdl/(?:EventPortType|PullPointSubscription)|docs\.oasis-open\.org/wsn/bw-2/(?:SubscriptionManager|NotificationProducer))/([A-Za-z0-9]+)$')
    if ($match.Success) { return "events.$($match.Groups[1].Value)" }
    throw "Unmapped source Action: $Action; record an explicit routing review."
}

function Get-OverlayActionSites([string]$Source, [string]$Path, [string]$Namespace) {
    $production = ($Source -split '#\[cfg\(test\)\]', 2)[0]
    $production = [regex]::Replace($production, '(?m)^\s*//[^\r\n]*', '')
    foreach ($call in [regex]::Matches($production, '\.(call|write)\s*\(\s*')) {
        $functions = [regex]::Matches($production.Substring(0, $call.Index), '\bfn\s+(\w+)')
        if ($functions.Count -eq 0) { throw "Overlay Action without source method: $Path" }
        $method = $functions[$functions.Count - 1].Groups[1].Value
        $arguments = $production.Substring($call.Index + $call.Length)
        # The private write helper forwards the operation already indexed at its caller.
        if ($Path -ceq 'src/overlays.rs' -and $method -ceq 'write' -and
            $call.Groups[1].Value -ceq 'call' -and $arguments -cmatch '^op,\s*response,\s*body\s*\)') {
            continue
        }
        $operation = [regex]::Match($arguments, '^"([A-Za-z0-9]+)"\s*,\s*"[A-Za-z0-9]+"\s*,')
        if (-not $operation.Success) { throw "Unsupported overlay Action: $($Path)::$method; audit extractor." }
        [pscustomobject]@{
            Site = "$($Path)::$method"
            Action = "$Namespace/$($operation.Groups[1].Value)"
        }
    }
}

function Get-LiteralActionSites([string]$Source, [string]$Path) {
    # Typed workflows outside src/client name full Action URIs inline, not as `const ACTION`.
    $production = ($Source -split '#\[cfg\(test\)\]', 2)[0]
    $production = [regex]::Replace($production, '(?m)^\s*//[^\r\n]*', '')
    $pattern = '"(http://(?:www\.onvif\.org/[^"\s]*/wsdl|docs\.oasis-open\.org/wsn/bw-2)/[^"\s]+)"'
    foreach ($literal in [regex]::Matches($production, $pattern)) {
        $action = $literal.Groups[1].Value
        # Namespace and value URIs do not end in an operation-shaped segment.
        if ($action -cnotmatch '/[A-Z][A-Za-z0-9]*$') { continue }
        $functions = [regex]::Matches($production.Substring(0, $literal.Index), '\bfn\s+(\w+)')
        if ($functions.Count -eq 0) { throw "Literal Action without source method: $Path" }
        [pscustomobject]@{
            Site = "${Path}::$($functions[$functions.Count - 1].Groups[1].Value)"
            Action = $action
        }
    }
}

function Get-DispatchTests([string]$Dispatch) {
    $parts = $Dispatch -split '#\[cfg\(test\)\]', 2
    if ($parts.Count -ne 2) { throw 'No dispatch test module; audit extractor.' }
    return $parts[1]
}

function Get-DynamicActionSites([string]$Dispatch) {
    # Run-time Actions come from dispatch.rs's DYNAMIC_ACTIONS test table, which
    # dynamic_actions_match_their_sources keeps equal to each client source.
    $tests = Get-DispatchTests $Dispatch
    $namespaces = @{}
    foreach ($constant in [regex]::Matches($tests, 'const (NS_[A-Z0-9_]+): &str = "([^"]+)";')) {
        $namespaces[$constant.Groups[1].Value] = $constant.Groups[2].Value
    }
    $table = [regex]::Match($tests, '(?s)const DYNAMIC_ACTIONS: &\[\(&str, &str, &str, Routing\)\] = &\[(.*?)\r?\n    \];')
    if (-not $table.Success) { throw 'DYNAMIC_ACTIONS table not found; audit extractor.' }
    $body = [regex]::Replace($table.Groups[1].Value, '(?m)^\s*//[^\r\n]*', '')
    $rows = [regex]::Matches($body, '\(\s*"([a-z_/]+\.rs)",\s*(NS_[A-Z0-9_]+),\s*"([A-Za-z0-9]+)",\s*(Routed|Unrouted),?\s*\)')
    if ($rows.Count -eq 0 -or [regex]::Matches($body, '\(').Count -ne $rows.Count) {
        throw 'Unrecognized DYNAMIC_ACTIONS row syntax; audit extractor.'
    }
    foreach ($row in $rows) {
        $namespace = $row.Groups[2].Value
        if (-not $namespaces.ContainsKey($namespace)) { throw "Unknown DYNAMIC_ACTIONS namespace: $namespace" }
        [pscustomobject]@{
            Site = "src/$($row.Groups[1].Value)"
            Action = "$($namespaces[$namespace])/$($row.Groups[3].Value)"
            Routed = $row.Groups[4].Value -ceq 'Routed'
        }
    }
}

function Get-UnroutedLiteralActions([string]$Dispatch) {
    $list = [regex]::Match((Get-DispatchTests $Dispatch), '(?s)const UNROUTED_CLIENT_ACTIONS: &\[&str\] =\s*&\[(.*?)\];')
    if (-not $list.Success) { throw 'UNROUTED_CLIENT_ACTIONS not found; audit extractor.' }
    foreach ($action in [regex]::Matches($list.Groups[1].Value, '"([^"]+)"')) { $action.Groups[1].Value }
}

function Get-ReaderSites([string]$Source, [string]$Path) {
    $lines = $Source -split '\r?\n'
    $symbol = '<module>'
    $test = $false
    for ($index = 0; $index -lt $lines.Count; $index++) {
        $line = $lines[$index]
        if ($line -match '^#\[cfg\(test\)\]') { $test = $true }
        if ($line -match '^\s*//') { continue }
        if ($line -match '\bfn\s+(\w+)') { $symbol = $matches[1]; continue }
        foreach ($match in [regex]::Matches($line, '\b(extract_tag|extract_all_tags|extract_attr|required_text|XmlNode::parse)\s*\(')) {
            [pscustomobject]@{
                Site = "${Path}::$symbol"
                Helper = $match.Groups[1].Value
                Kind = if ($test) { 'test' } else { 'production' }
            }
        }
    }
}

function Assert-IndexEqual($Expected, $Actual, [string]$Label) {
    # A multiset catches moved/added/removed occurrences, not merely unique names.
    $counts = [System.Collections.Generic.Dictionary[string,int]]::new([System.StringComparer]::Ordinal)
    foreach ($item in $Expected) {
        if (-not $counts.ContainsKey($item)) { $counts[$item] = 0 }
        $counts[$item]++
    }
    foreach ($item in $Actual) {
        if (-not $counts.ContainsKey($item) -or $counts[$item] -eq 0) {
            throw "$Label unexpected entry: $item"
        }
        $counts[$item]--
    }
    foreach ($item in $counts.Keys) {
        if ($counts[$item] -ne 0) { throw "$Label missing entry: $item" }
    }
}

function Get-AuditRows([string]$Document, [string]$Kind) {
    foreach ($match in [regex]::Matches($Document, '(?m)^\| `(src/[^`]+)` \| `([^`]+)` \| `([^`]+)` \|$')) {
        $site = $match.Groups[1].Value
        $value = $match.Groups[2].Value
        $last = $match.Groups[3].Value
        if ($Kind -eq 'action' -and $value.StartsWith('http://')) { "$site|$value|$last" }
        if ($Kind -eq 'reader' -and $last -match '^(production|test):[1-9][0-9]*$') {
            $parts = $last.Split(':')
            for ($i = 0; $i -lt [int]$parts[1]; $i++) { "$site|$value|$($parts[0])" }
        }
    }
}
