"""Canonical transport bridge. Rust retains admission and output verification.

Legacy qualification is checked for runtime identity only. Supported contracts
must additionally be declared; readiness never adds SemanticTaskIR support.
"""

import datetime
import re
from urllib.parse import urlsplit, urlunsplit


def solver_loopback(endpoint):
    """Require the exact local Ollama origin, including a valid explicit port."""
    if not isinstance(endpoint, str):
        return False
    try:
        port = urlsplit(endpoint).port
    except ValueError:
        return False
    # Compare the original input so URL normalization cannot hide extra components.
    return bool(port) and endpoint == urlunsplit(('http', f'127.0.0.1:{port}', '', '', ''))


def solver_observation(registry, profile, error_type):
    """Observe the CPU-only, single-slot coding service without warming a model."""
    runtime = registry.runtime
    if (profile.get('role') != 'coding-solver'
            or registry.state['aliases'].get('coding-solver') != profile['model_id']
            or profile.get('model_family') != 'qwen3'
            or profile.get('runtime') != 'ollama'
            or 'patch-v1' not in profile['supported_output_contracts']
            or runtime.acceleration != 'cpu'
            or not solver_loopback(runtime.endpoint)):
        raise error_type('contract_unsupported')
    source = profile.get('provenance', {}).get('source', '')
    variant = re.fullmatch(r'https://ollama\.com/library/qwen3:([0-9]+(?:\.[0-9]+)?b)(?:-[a-zA-Z0-9_.-]+)?', source)
    if not variant or profile.get('model_version') != '3-' + variant[1]:
        raise error_type('provenance_changed')
    registry.qualified(profile)
    models = runtime.call('/api/ps').get('models')
    if not isinstance(models, list) or len(models) != 1 or not isinstance(models[0], dict):
        raise error_type('runtime_model_mismatch')
    loaded = models[0]
    details = loaded.get('details')
    if (loaded.get('name') != profile['runtime_model']
            or loaded.get('digest') not in (profile['artifact_digest'],
                                            profile['artifact_digest'].removeprefix('sha256:'))
            or type(loaded.get('size_vram')) is not int or loaded['size_vram'] != 0
            or type(loaded.get('context_length')) is not int
            or loaded['context_length'] != profile['context_limit']
            or not isinstance(details, dict) or details.get('family') != 'qwen3'
            or details.get('quantization_level') != profile['quantization']
            or not isinstance(details.get('parameter_size'), str)):
        raise error_type('runtime_model_mismatch')
    try:
        expiry = datetime.datetime.fromisoformat(loaded['expires_at'].replace('Z', '+00:00'))
        if expiry <= datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=runtime.timeout):
            raise error_type('runtime_model_mismatch')
    except (AttributeError, KeyError, TypeError, ValueError, OverflowError) as error:
        raise error_type('runtime_response_invalid') from error
    return {'schema': 'solver-observation/v1', 'model_id': profile['model_id'],
            'model_version': profile['model_version'], 'artifact_digest': profile['artifact_digest'],
            'runtime_version': profile['runtime_version'], 'template_digest': profile['template_digest'],
            'variant': variant[1], 'parameter_size': details['parameter_size'].lower(),
            'quantization': profile['quantization'].lower(),
            'context_tokens': loaded['context_length']}


def invoke(registry, request, error_type):
    # The entrypoint supplies its error class; importing service here would
    # create a different class when service.py runs as __main__.

    def require(condition, code='request_invalid'):
        if not condition:
            raise error_type(code)

    observing = request.get('schema_version') == 'solver-observation/v1'
    require(observing or request.get('schema_version') == '1.0')
    if observing:
        require(set(request) == {'schema_version', 'model_id'})
    profile = registry.profile(request.get('model_id'))
    require(profile['lifecycle'] == 'active', 'active_model_missing')
    solving = profile.get('role') == 'coding-solver'
    if not solving and request.get('output_contract') == 'patch-v1':
        raise error_type('contract_unsupported')
    if observing:
        return solver_observation(registry, profile, error_type)
    if solving:
        require(request.get('output_contract') == 'patch-v1', 'contract_unsupported')
        solver_observation(registry, profile, error_type)
    else:
        registry.qualified(profile)
    require(request.get('artifact_digest') == profile['artifact_digest']
            and request.get('model_version') == profile['model_version'], 'provenance_changed')
    require(request.get('input_contract') in profile['supported_input_contracts']
            and request.get('output_contract') in profile['supported_output_contracts'], 'contract_unsupported')
    messages = request.get('messages')
    require(isinstance(messages, list) and len(messages) == 2)
    require([m.get('role') for m in messages if isinstance(m, dict)] == ['system', 'user'])
    require(all(isinstance(m.get('content'), str) and m['content'] for m in messages))
    maximum = request.get('max_output_tokens')
    context = request.get('context_limit')
    require(type(maximum) is int and type(context) is int
            and 0 < maximum < context <= profile['context_limit'])
    options = request.get('options')
    require(isinstance(options, dict) and set(options) <= {'temperature', 'top_p', 'top_k', 'stop', 'seed'})
    for name, value in options.items():
        if name in ('temperature', 'top_p'):
            require(type(value) in (int, float) and (0 <= value <= 2 if name == 'temperature' else 0 < value <= 1))
        elif name in ('top_k', 'seed'):
            require(type(value) is int and value >= (1 if name == 'top_k' else 0))
        else:
            require(isinstance(value, list) and value and all(isinstance(s, str) and s for s in value))
    mode = request.get('structured_output_mode')
    require(mode in ('JSON', 'JSON_SCHEMA'), 'contract_unsupported')
    schema = request.get('output_schema')
    require(isinstance(schema, dict))
    if solving:
        require(mode == 'JSON_SCHEMA' and context == profile['context_limit'] and maximum <= 2048)
    options = {**options, 'num_predict': maximum, 'num_ctx': context}
    if registry.runtime.acceleration == 'cpu':
        options['num_gpu'] = 0
    result = registry.runtime.call('/api/chat', {
        'model': profile['runtime_model'], 'messages': messages, 'stream': False,
        'think': False, 'format': schema if mode == 'JSON_SCHEMA' else 'json', 'options': options,
    })
    require(result.get('model') == profile['runtime_model'], 'provenance_changed')
    require(result.get('done') is True and result.get('done_reason') == 'stop', 'output_incomplete')
    message = result.get('message', {})
    require(isinstance(message, dict) and isinstance(message.get('content'), str)
            and not message.get('tool_calls'), 'output_invalid')
    # Recheck immutable runtime provenance after generation as well as before.
    if solving:
        solver_observation(registry, profile, error_type)
    else:
        registry.runtime.check(profile)
    response = {'schema_version': '1.0', 'kind': 'proposal', 'model_id': profile['model_id'],
                'model_version': profile['model_version'], 'artifact_digest': profile['artifact_digest'],
                'content': message['content']}
    if 'prompt_eval_count' in result and 'eval_count' in result:
        require(all(type(result[k]) is int and result[k] >= 0 for k in ('prompt_eval_count', 'eval_count')),
                'runtime_response_invalid')
        response['usage'] = {'prompt_tokens': result['prompt_eval_count'], 'completion_tokens': result['eval_count']}
    return response
