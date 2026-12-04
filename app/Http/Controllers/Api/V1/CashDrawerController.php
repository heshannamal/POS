<?php

namespace App\Http\Controllers\Api\V1;

use App\Http\Controllers\Controller;
use App\Models\AuditLog;
use App\Models\Tenant;
use App\Services\PosBranchAccess;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;

class CashDrawerController extends Controller
{
    /**
     * Authorize and audit an attempted manual drawer opening.
     * Hardware execution happens on the Windows device, not the server.
     */
    public function authorizeManual(Request $request, Tenant $tenant, int $shift): JsonResponse
    {
        $data = $request->validate([
            'reason' => 'required|string|min:5|max:300',
        ]);

        DB::transaction(function () use ($request, $tenant, $shift, $data): void {
            Tenant::whereKey($tenant->id)->lockForUpdate()->firstOrFail();
            $row = DB::table('pos_shifts')->where('tenant_id', $tenant->id)
                ->where('id', $shift)->whereNull('closed_at')->lockForUpdate()->first();
            abort_unless($row, 404, 'There is no open shift for this drawer.');

            $register = DB::table('pos_registers')->where('tenant_id', $tenant->id)
                ->where('id', $row->register_id)->first();
            abort_unless($register, 404);
            app(PosBranchAccess::class)->ensure($request->user(), $tenant, (int) $register->branch_id);
            abort_unless(
                (int) $row->user_id === (int) $request->user()->id || $request->user()->isOwnerOf($tenant),
                403,
                'This is not your cashier shift.'
            );

            AuditLog::create([
                'tenant_id' => $tenant->id,
                'actor_id' => $request->user()->id,
                'action' => 'pos.drawer.manual_open_requested',
                'subject_type' => 'pos_shift',
                'subject_id' => $shift,
                'metadata' => [
                    'branch_id' => $register->branch_id,
                    'register_id' => $row->register_id,
                    'reason' => $data['reason'],
                    'device_id' => $request->attributes->get('pos_api_device')->id,
                    'execution_status' => 'device_not_yet_confirmed',
                ],
                'ip_address' => $request->ip(),
            ]);
        }, 3);

        return response()->json([
            'message' => 'Manual drawer request authorized and audited. The desktop can now attempt the pulse.',
        ]);
    }
}
