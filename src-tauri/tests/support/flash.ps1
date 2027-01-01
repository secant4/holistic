# Used by the ignored test hardware_audio_video_sync: a small window in the screen corner that flashes white
# while a very quiet tone plays, three times. The tone is high, where music that plays meanwhile has little. It never takes focus and closes by itself.
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition 'public class NF : System.Windows.Forms.Form { protected override bool ShowWithoutActivation { get { return true; } } }'
$ms = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter $ms; $n = 12000
$w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36+$n*2)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt ')); $w.Write(16); $w.Write([int16]1); $w.Write([int16]1); $w.Write(48000); $w.Write(96000); $w.Write([int16]2); $w.Write([int16]16); $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]($n*2))
for ($i=0;$i -lt $n;$i++){ $w.Write([int16](400*[Math]::Sin(2*[Math]::PI*14000*$i/48000))) }
$ms.Position = 0; $p = New-Object Media.SoundPlayer $ms; $p.Load()
$f = New-Object NF; $f.Text='HolisticSync'; $f.FormBorderStyle='None'; $f.ShowInTaskbar=$false; $f.StartPosition='Manual'; $f.Location=New-Object Drawing.Point(4,4); $f.Size=New-Object Drawing.Size(256,144); $f.BackColor='Black'
$script:t=0; $tm = New-Object Windows.Forms.Timer; $tm.Interval=250
$tm.Add_Tick({ $script:t++; if ($script:t -eq 4) { $p.Play() } # wakes the audio device; the first sound is always late
  if (@(20,27,38) -contains $script:t) { $f.BackColor='White'; $f.Refresh(); $p.Play() } elseif ($f.BackColor.Name -eq 'White') { $f.BackColor='Black'; $f.Refresh() }; if ($script:t -gt 48) { $f.Close() } })
$f.TopMost=$true; $tm.Start(); [Windows.Forms.Application]::Run($f)
