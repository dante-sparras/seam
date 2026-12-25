#requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Title,
    [Parameter(Mandatory)][string] $Report,
    [int] $Left = 60,
    [int] $Top = 60,
    [int] $Seconds = 60
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$references = 'System.Windows.Forms', 'System.Drawing.Primitives', 'System.ComponentModel.Primitives', 'System.Windows.Forms.Primitives'
Add-Type -ReferencedAssemblies $references -TypeDefinition @'
public class QuietForm : System.Windows.Forms.Form
{
    protected override bool ShowWithoutActivation { get { return true; } }
}
'@

$form = [QuietForm]::new()
$form.Text = $Title
$form.StartPosition = 'Manual'
$form.AutoScaleMode = 'None'
$form.SetBounds($Left, $Top, 360, 300)
$note = [Windows.Forms.TextBox]::new()
$note.AccessibleName = 'Note'
$note.SetBounds(10, 10, 300, 25)
$save = [Windows.Forms.Button]::new()
$save.Text = 'Save'
$save.SetBounds(10, 50, 100, 30)
$list = [Windows.Forms.ListBox]::new()
$list.AccessibleName = 'Lines'
$list.SetBounds(10, 95, 300, 100)
1..60 | ForEach-Object { $null = $list.Items.Add("Line $_") }
$form.Controls.AddRange(@($note, $save, $list))

$script:clicks = 0
$write = {
    $corner = $save.PointToScreen([Drawing.Point]::new(50, 15))
    $state = @{ clicks = $script:clicks; text = $note.Text; saveX = $corner.X; saveY = $corner.Y; handle = [long] $form.Handle }
    $unfinished = "$Report.unfinished"
    Set-Content -LiteralPath $unfinished -Value ($state | ConvertTo-Json -Compress)
    Move-Item -LiteralPath $unfinished -Destination $Report -Force
}
$save.add_Click({ $script:clicks++; & $write })
$note.add_TextChanged($write)
$form.add_Shown($write)
$timer = [Windows.Forms.Timer]::new()
$timer.Interval = 1000 * $Seconds
$timer.add_Tick({ $form.Close() })
$timer.Start()
[Windows.Forms.Application]::Run($form)
